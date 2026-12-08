/**
 * Every web page or mail address the app opens with the system's own app. The Tauri opener allows
 * exactly these (`opener:allow-open-url` in `src-tauri/capabilities/main.json`),
 * and `externalUrls.test.ts` keeps the two lists the same, so a link added
 * here without the capability fails a test instead of failing in the app.
 */
export const externalUrls = {
  licencePurchase: "https://buy.stripe.com/9B63cx8cV8R8c3gfDf87K00",
  onlineGuide: "https://pc.theswitchify.app",
  assistantGuide: "https://pc.theswitchify.app/using/other-apps/",
  scanningGuide: "https://pc.theswitchify.app/using/scanning-settings/#how-scanning-works",
  licenceAndCredits: "https://pc.theswitchify.app/licence/",
  privacyPolicy: "https://www.theswitchify.app/privacy",
  sourceCode: "https://github.com/switchifyapp/switchify-pc",
  licenceText: "https://github.com/switchifyapp/switchify-pc/blob/main/LICENSE",
  mobileDownload: "https://play.google.com/store/apps/details?id=com.enaboapps.switchify",
  supportEmail: "mailto:info@theswitchify.app",
} as const;

export type ExternalUrl = (typeof externalUrls)[keyof typeof externalUrls];
