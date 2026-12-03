import { useOpenUrl } from "../ui/useOpenUrl";
import { ExternalLink } from "lucide-react";
import { Button } from "../ui/controls";

// Keep this URL and the exact Tauri opener scope in sync.
export const licencePurchaseUrl = "https://buy.stripe.com/9B63cx8cV8R8c3gfDf87K00";

export function BuyLicence() {
  const { busy, failed, open } = useOpenUrl(licencePurchaseUrl);
  return <div className="licence-buy">
    <Button className="secondary" disabled={busy} onClick={() => void open()}>
      Buy licence <ExternalLink size={18} aria-hidden="true" />
    </Button>
    {failed && <p className="field-error" role="alert">Could not open checkout in your browser. Try again when your browser is available.</p>}
  </div>;
}
