//! Safe CoreBluetooth peripheral adapter for macOS.
//!
//! Publishes GATT services and reports what CoreBluetooth says about them as
//! [`PeripheralEvent`]s. What an event means to Switchify is decided in
//! `macos.rs`.

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread, DefinedClass, Message};
use objc2_core_bluetooth::{
    CBATTError, CBATTRequest, CBAdvertisementDataLocalNameKey, CBAdvertisementDataServiceUUIDsKey,
    CBAttributePermissions, CBCentral, CBCharacteristic, CBCharacteristicProperties,
    CBManagerState, CBMutableCharacteristic, CBMutableService, CBPeripheralManager,
    CBPeripheralManagerDelegate, CBService, CBUUID,
};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSString};
use uuid::Uuid;

/// The serial queue CoreBluetooth calls the delegate on.
const CALLBACK_QUEUE_LABEL: &str = "com.enaboapps.switchify.pc.bluetooth";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeripheralManagerState {
    Unknown,
    Resetting,
    Unsupported,
    Unauthorized,
    PoweredOff,
    PoweredOn,
}

impl From<CBManagerState> for PeripheralManagerState {
    fn from(state: CBManagerState) -> Self {
        match state {
            CBManagerState::Resetting => Self::Resetting,
            CBManagerState::Unsupported => Self::Unsupported,
            CBManagerState::Unauthorized => Self::Unauthorized,
            CBManagerState::PoweredOff => Self::PoweredOff,
            CBManagerState::PoweredOn => Self::PoweredOn,
            _ => Self::Unknown,
        }
    }
}

/// Something CoreBluetooth reported, in the order it reported it.
pub enum PeripheralEvent {
    StateChanged(PeripheralManagerState),
    ServiceAdded {
        service: PublishedService,
        succeeded: bool,
    },
    AdvertisingStarted {
        succeeded: bool,
    },
    Subscribed {
        central: Central,
        characteristic: Characteristic,
    },
    Unsubscribed {
        central: Central,
        characteristic: Characteristic,
    },
    ReadyToUpdate,
    ReadRequested(AttRequest),
    WritesRequested(Vec<AttRequest>),
}

// SAFETY: an event owns retained CoreBluetooth references, and retaining and
// releasing are thread-safe. Each event is moved once, from the callback queue
// to the main thread. The delegate keeps no reference to its contents, and all
// use of them is confined to the main thread.
unsafe impl Send for PeripheralEvent {}

type EventHandler = Box<dyn Fn(PeripheralEvent) + Send + Sync>;

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does
    // not implement Drop.
    #[unsafe(super(NSObject))]
    #[ivars = EventHandler]
    struct PeripheralDelegate;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for PeripheralDelegate {}

    // SAFETY: each method has the signature CoreBluetooth declares for it.
    unsafe impl CBPeripheralManagerDelegate for PeripheralDelegate {
        #[unsafe(method(peripheralManagerDidUpdateState:))]
        fn did_update_state(&self, manager: &CBPeripheralManager) {
            self.report(PeripheralEvent::StateChanged(manager_state(manager)));
        }

        #[unsafe(method(peripheralManager:didAddService:error:))]
        fn did_add_service(
            &self,
            _manager: &CBPeripheralManager,
            service: &CBService,
            error: Option<&NSError>,
        ) {
            self.report(PeripheralEvent::ServiceAdded {
                service: PublishedService(service.retain()),
                succeeded: error.is_none(),
            });
        }

        #[unsafe(method(peripheralManagerDidStartAdvertising:error:))]
        fn did_start_advertising(&self, _manager: &CBPeripheralManager, error: Option<&NSError>) {
            self.report(PeripheralEvent::AdvertisingStarted {
                succeeded: error.is_none(),
            });
        }

        #[unsafe(method(peripheralManager:central:didSubscribeToCharacteristic:))]
        fn did_subscribe(
            &self,
            _manager: &CBPeripheralManager,
            central: &CBCentral,
            characteristic: &CBCharacteristic,
        ) {
            self.report(PeripheralEvent::Subscribed {
                central: Central(central.retain()),
                characteristic: Characteristic(characteristic.retain()),
            });
        }

        #[unsafe(method(peripheralManager:central:didUnsubscribeFromCharacteristic:))]
        fn did_unsubscribe(
            &self,
            _manager: &CBPeripheralManager,
            central: &CBCentral,
            characteristic: &CBCharacteristic,
        ) {
            self.report(PeripheralEvent::Unsubscribed {
                central: Central(central.retain()),
                characteristic: Characteristic(characteristic.retain()),
            });
        }

        #[unsafe(method(peripheralManagerIsReadyToUpdateSubscribers:))]
        fn is_ready_to_update(&self, _manager: &CBPeripheralManager) {
            self.report(PeripheralEvent::ReadyToUpdate);
        }

        #[unsafe(method(peripheralManager:didReceiveReadRequest:))]
        fn did_receive_read(&self, _manager: &CBPeripheralManager, request: &CBATTRequest) {
            self.report(PeripheralEvent::ReadRequested(AttRequest(request.retain())));
        }

        #[unsafe(method(peripheralManager:didReceiveWriteRequests:))]
        fn did_receive_writes(
            &self,
            _manager: &CBPeripheralManager,
            requests: &NSArray<CBATTRequest>,
        ) {
            self.report(PeripheralEvent::WritesRequested(
                requests.iter().map(AttRequest).collect(),
            ));
        }
    }
);

impl PeripheralDelegate {
    fn new(handler: EventHandler) -> Retained<Self> {
        let this = Self::alloc().set_ivars(handler);
        // SAFETY: NSObject's `init` takes no arguments and is always valid on
        // a freshly allocated object whose ivars are set.
        unsafe { msg_send![super(this), init] }
    }

    fn report(&self, event: PeripheralEvent) {
        (self.ivars())(event);
    }
}

/// Owns a `CBPeripheralManager` and the delegate it reports to.
pub struct PeripheralManager {
    manager: Retained<CBPeripheralManager>,
    /// CoreBluetooth holds its delegate weakly, so it is kept alive here.
    _delegate: Retained<PeripheralDelegate>,
}

impl PeripheralManager {
    /// `handler` runs on a private serial queue, never on the calling thread.
    pub fn new(handler: impl Fn(PeripheralEvent) + Send + Sync + 'static) -> Self {
        let delegate = PeripheralDelegate::new(Box::new(handler));
        let queue = DispatchQueue::new(CALLBACK_QUEUE_LABEL, None);
        // SAFETY: the delegate implements the protocol and its handler is Send
        // and Sync, so it may be called on `queue`, which is serial and which
        // the manager retains.
        let manager = unsafe {
            CBPeripheralManager::initWithDelegate_queue(
                CBPeripheralManager::alloc(),
                Some(ProtocolObject::from_ref(&*delegate)),
                Some(&queue),
            )
        };
        Self {
            manager,
            _delegate: delegate,
        }
    }

    pub fn state(&self) -> PeripheralManagerState {
        manager_state(&self.manager)
    }

    /// The result arrives as [`PeripheralEvent::ServiceAdded`].
    pub fn add_service(&self, service: &LocalService) {
        // SAFETY: the service is a valid object that has not been published.
        unsafe { self.manager.addService(&service.0) };
    }

    pub fn remove_all_services(&self) {
        // SAFETY: the call has no preconditions.
        unsafe { self.manager.removeAllServices() };
    }

    /// The result arrives as [`PeripheralEvent::AdvertisingStarted`].
    pub fn start_advertising(&self, local_name: &str, service_uuid: Uuid) {
        let local_name = NSString::from_str(local_name);
        let service_uuids = NSArray::from_retained_slice(&[bluetooth_uuid(service_uuid)]);
        // SAFETY: both are constant strings the CoreBluetooth framework exports.
        let keys = unsafe {
            [
                CBAdvertisementDataLocalNameKey,
                CBAdvertisementDataServiceUUIDsKey,
            ]
        };
        let values: [&AnyObject; 2] = [&local_name, &service_uuids];
        let advertisement = NSDictionary::from_slices(&keys, &values);
        // SAFETY: these are the two keys a peripheral may advertise, each with
        // the value type CoreBluetooth documents: a string and an array of
        // CBUUIDs.
        unsafe { self.manager.startAdvertising(Some(&advertisement)) };
    }

    pub fn stop_advertising(&self) {
        // SAFETY: the call has no preconditions.
        unsafe { self.manager.stopAdvertising() };
    }

    pub fn respond_to_request(&self, request: &AttRequest, result: CBATTError) {
        // SAFETY: the request came from CoreBluetooth and is still retained.
        unsafe { self.manager.respondToRequest_withResult(&request.0, result) };
    }

    /// Sends `value` to `central`, or to every subscriber when it is `None`.
    /// Returns false when CoreBluetooth's queue is full; it then reports
    /// [`PeripheralEvent::ReadyToUpdate`] once there is room.
    pub fn update_value(
        &self,
        value: &[u8],
        characteristic: &LocalCharacteristic,
        central: Option<&Central>,
    ) -> bool {
        let centrals = central.map(|central| NSArray::from_slice(&[&*central.0]));
        // SAFETY: every argument is a valid object of the declared type.
        unsafe {
            self.manager
                .updateValue_forCharacteristic_onSubscribedCentrals(
                    &NSData::with_bytes(value),
                    &characteristic.0,
                    centrals.as_deref(),
                )
        }
    }
}

impl Drop for PeripheralManager {
    fn drop(&mut self) {
        // SAFETY: clearing the delegate is always allowed. A callback already
        // running keeps its own reference to the delegate, and its event is
        // dropped by the manager generation check in `macos.rs`.
        unsafe { self.manager.setDelegate(None) };
    }
}

/// A characteristic this computer publishes.
pub struct LocalCharacteristic(Retained<CBMutableCharacteristic>);

impl LocalCharacteristic {
    /// CoreBluetooth answers reads of a fixed `value` itself, and allows one
    /// only on a characteristic that can be read and nothing else.
    pub fn new(
        uuid: Uuid,
        properties: CBCharacteristicProperties,
        permissions: CBAttributePermissions,
        value: Option<&[u8]>,
    ) -> Self {
        let value = value.map(NSData::with_bytes);
        // SAFETY: every argument is a valid object of the declared type.
        Self(unsafe {
            CBMutableCharacteristic::initWithType_properties_value_permissions(
                CBMutableCharacteristic::alloc(),
                &bluetooth_uuid(uuid),
                properties,
                value.as_deref(),
                permissions,
            )
        })
    }

    /// Whether a phone's request is for this object, rather than for one with
    /// the same UUID from before a Bluetooth reset.
    pub fn is_same(&self, characteristic: &Characteristic) -> bool {
        object_id(&*self.0) == object_id(&*characteristic.0)
    }
}

/// What a phone sees of one published characteristic.
#[cfg(test)]
#[derive(Debug, PartialEq)]
pub struct CharacteristicLayout {
    pub uuid: Option<Uuid>,
    pub properties: CBCharacteristicProperties,
    pub permissions: CBAttributePermissions,
    pub value: Option<Vec<u8>>,
}

/// A primary service this computer publishes.
pub struct LocalService(Retained<CBMutableService>);

impl LocalService {
    pub fn new(uuid: Uuid, characteristics: &[&LocalCharacteristic]) -> Self {
        let characteristics: Vec<&CBCharacteristic> = characteristics
            .iter()
            .map(|characteristic| &**characteristic.0)
            .collect();
        // SAFETY: the UUID is a valid object, and the array holds newly made
        // characteristics that belong to no other service.
        Self(unsafe {
            let service = CBMutableService::initWithType_primary(
                CBMutableService::alloc(),
                &bluetooth_uuid(uuid),
                true,
            );
            service.setCharacteristics(Some(&NSArray::from_slice(&characteristics)));
            service
        })
    }

    /// Whether a callback is about this object, rather than about one with the
    /// same UUID from before a Bluetooth reset.
    pub fn is_same(&self, service: &PublishedService) -> bool {
        object_id(&*self.0) == object_id(&*service.0)
    }

    #[cfg(test)]
    pub fn layout(&self) -> Vec<CharacteristicLayout> {
        // SAFETY: reading the characteristics of a valid service has no
        // preconditions.
        let characteristics = unsafe { self.0.characteristics() }.unwrap();
        characteristics
            .iter()
            .map(|characteristic| {
                let local = characteristic
                    .downcast_ref::<CBMutableCharacteristic>()
                    .unwrap();
                // SAFETY: reading properties of a valid characteristic has no
                // preconditions.
                let (properties, permissions, value) =
                    unsafe { (local.properties(), local.permissions(), local.value()) };
                let value = value.map(|value| value.to_vec());
                CharacteristicLayout {
                    uuid: Characteristic(characteristic).uuid(),
                    properties,
                    permissions,
                    value,
                }
            })
            .collect()
    }
}

/// A service named in a callback.
pub struct PublishedService(Retained<CBService>);

/// A characteristic named in a callback.
pub struct Characteristic(Retained<CBCharacteristic>);

impl Characteristic {
    /// `None` for a short Bluetooth SIG UUID, which Switchify never publishes.
    pub fn uuid(&self) -> Option<Uuid> {
        // SAFETY: reading the UUID of a valid attribute has no preconditions.
        let data = unsafe { self.0.UUID().data() };
        Uuid::from_slice(&data.to_vec()).ok()
    }
}

/// A connected phone.
pub struct Central(Retained<CBCentral>);

impl Central {
    pub fn identifier(&self) -> String {
        // SAFETY: reading the identifier of a valid peer has no preconditions.
        unsafe { self.0.identifier() }.UUIDString().to_string()
    }

    /// The most bytes one notification to this phone can carry.
    pub fn maximum_update_value_length(&self) -> usize {
        // SAFETY: reading a property of a valid central has no preconditions.
        unsafe { self.0.maximumUpdateValueLength() }
    }
}

/// A phone's read or write, waiting for a response.
pub struct AttRequest(Retained<CBATTRequest>);

impl AttRequest {
    pub fn central(&self) -> Central {
        // SAFETY: reading a property of a valid request has no preconditions.
        Central(unsafe { self.0.central() })
    }

    pub fn characteristic(&self) -> Characteristic {
        // SAFETY: reading a property of a valid request has no preconditions.
        Characteristic(unsafe { self.0.characteristic() })
    }

    pub fn offset(&self) -> usize {
        // SAFETY: reading a property of a valid request has no preconditions.
        unsafe { self.0.offset() }
    }

    pub fn value(&self) -> Option<Vec<u8>> {
        // SAFETY: reading a property of a valid request has no preconditions.
        unsafe { self.0.value() }.map(|value| value.to_vec())
    }

    /// Sets the bytes a read is answered with.
    pub fn set_value(&self, value: &[u8]) {
        // SAFETY: the data is a valid object, and the request copies it.
        unsafe { self.0.setValue(Some(&NSData::with_bytes(value))) };
    }
}

fn manager_state(manager: &CBPeripheralManager) -> PeripheralManagerState {
    // SAFETY: reading the state of a valid manager has no preconditions.
    unsafe { manager.state() }.into()
}

fn bluetooth_uuid(uuid: Uuid) -> Retained<CBUUID> {
    // SAFETY: CoreBluetooth accepts 2, 4 or 16 bytes, and a UUID is 16.
    unsafe { CBUUID::UUIDWithData(&NSData::with_bytes(uuid.as_bytes())) }
}

/// Which object this is, whatever class it is seen as.
fn object_id<T>(object: &T) -> *const () {
    std::ptr::from_ref(object).cast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{sel, ClassType};

    const FIRST_UUID: Uuid = Uuid::from_u128(0x7a78f7e8_1d6d_4d92_9ef0_1f89d3db21f4);
    const SECOND_UUID: Uuid = Uuid::from_u128(0x7a78f7e9_1d6d_4d92_9ef0_1f89d3db21f4);

    fn characteristic(uuid: Uuid) -> LocalCharacteristic {
        LocalCharacteristic::new(
            uuid,
            CBCharacteristicProperties::Notify,
            CBAttributePermissions::empty(),
            None,
        )
    }

    /// The same characteristic as a callback would name it.
    fn reported(characteristic: &LocalCharacteristic) -> Characteristic {
        Characteristic(Retained::into_super(characteristic.0.clone()))
    }

    #[test]
    fn a_characteristic_keeps_its_uuid() {
        assert_eq!(
            reported(&characteristic(FIRST_UUID)).uuid(),
            Some(FIRST_UUID)
        );
        assert_eq!(
            reported(&characteristic(SECOND_UUID)).uuid(),
            Some(SECOND_UUID)
        );
    }

    #[test]
    fn a_rebuilt_characteristic_is_not_the_same_one() {
        let current = characteristic(FIRST_UUID);
        let rebuilt = characteristic(FIRST_UUID);
        assert!(current.is_same(&reported(&current)));
        assert!(!current.is_same(&reported(&rebuilt)));
    }

    #[test]
    fn a_rebuilt_service_is_not_the_same_one() {
        let reported =
            |service: &LocalService| PublishedService(Retained::into_super(service.0.clone()));
        let current = LocalService::new(FIRST_UUID, &[]);
        let rebuilt = LocalService::new(FIRST_UUID, &[]);
        assert!(current.is_same(&reported(&current)));
        assert!(!current.is_same(&reported(&rebuilt)));
    }

    #[test]
    fn manager_states_are_told_apart() {
        for (reported, expected) in [
            (CBManagerState::Unknown, PeripheralManagerState::Unknown),
            (CBManagerState::Resetting, PeripheralManagerState::Resetting),
            (
                CBManagerState::Unsupported,
                PeripheralManagerState::Unsupported,
            ),
            (
                CBManagerState::Unauthorized,
                PeripheralManagerState::Unauthorized,
            ),
            (
                CBManagerState::PoweredOff,
                PeripheralManagerState::PoweredOff,
            ),
            (CBManagerState::PoweredOn, PeripheralManagerState::PoweredOn),
            (CBManagerState(99), PeripheralManagerState::Unknown),
        ] {
            assert_eq!(PeripheralManagerState::from(reported), expected);
        }
    }

    /// Every callback but the first is optional, so CoreBluetooth silently
    /// skips one the delegate does not answer to.
    #[test]
    fn the_delegate_answers_every_callback_switchify_needs() {
        for selector in [
            sel!(peripheralManagerDidUpdateState:),
            sel!(peripheralManager:didAddService:error:),
            sel!(peripheralManagerDidStartAdvertising:error:),
            sel!(peripheralManager:central:didSubscribeToCharacteristic:),
            sel!(peripheralManager:central:didUnsubscribeFromCharacteristic:),
            sel!(peripheralManagerIsReadyToUpdateSubscribers:),
            sel!(peripheralManager:didReceiveReadRequest:),
            sel!(peripheralManager:didReceiveWriteRequests:),
        ] {
            assert!(
                PeripheralDelegate::class().responds_to(selector),
                "{selector:?}"
            );
        }
    }
}
