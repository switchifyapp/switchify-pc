---
title: Licence
description: Switchify PC is open source under the GNU Affero General Public License v3, and the parts it includes from other projects keep their own licences.
---

## Switchify PC

Switchify PC is open source software. It is licensed under the [GNU Affero General Public License, version 3](https://github.com/switchifyapp/switchify-pc/blob/main/LICENSE) (AGPL v3).

## Purchase keys and the trial

Builds with licensing enabled provide a full 30-day trial on this computer.
A Switchify PC licence covers one computer. When the trial ends,
computer scanning, dwell clicking and mobile control stop. Settings, account
management and licence entry remain available. Ordinary development builds do
not enable paid licensing.

Open **Settings**, then **Account and licence** to find the Licence section.
Builds without accounts have a **Licence** category instead.

During the trial, a notice at the top of the app shows how many days remain.
It also points to Settings for licence options. The notice
disappears once this computer is licensed, and returns when 7 days or fewer
remain in its offline allowance.

## Bought from a reseller?

If you bought Switchify PC from AT Superstore or another reseller, use the key
from your order. You do not need to buy again or wait for a Switchify email.

1. Connect to the internet and copy the whole key from your order.
2. Choose **Use a licence key** in the trial notice or open the **Licence** section in Settings.
3. Choose **Paste and activate**. If you entered the key by hand, choose **Activate key** instead.
4. Check that the status shows this computer is licensed.

If your key is missing, contact the seller with your order number. If you still
need help, email info@theswitchify.app with the seller's name and order number.
Keep the key private. Do not send it or a screenshot of it to support.

## Buying directly from Switchify

**Buy licence** opens checkout in your default browser. It appears in the
trial notice and in the **Licence** section when this computer is not licensed.
It opens Stripe checkout for a one-time purchase covering one computer.
An internet connection is needed to open checkout. Your purchase email includes
your key and a **Switchify-PC.licence** attachment that you can save and import.

## Activation and offline access

Open the **Licence** section to paste a key, choose **Paste and activate**, or
choose **Import licence file** to open a saved text licence file. Your trial
days or active licence appear in the status panel at the top of the section.
Connect to the internet for the first activation. No Switchify account is
required. The app checks at launch and daily while running; each successful
check allows up to 30 days offline. The Licence section shows the last successful
check and days remaining. When 7 days or fewer remain, the app shows a reminder,
including at 3 days and 1 day. Choose **Check licence now** after reconnecting.
A failed check leaves the existing allowance intact; it does not add extra days.
If the app says it could not verify the request, check that you used the complete
purchase key and that your computer's date and time are correct. Try again, or
contact info@theswitchify.app if the message continues. This message does not
revoke an existing allowance. If the app instead asks you to connect, check your
internet connection before retrying.

After restarting the app, Switchify PC checks the saved licence against this
computer's protected installation credentials. If your credential store is
locked or unavailable, the app still opens and keeps your saved licence, but
paid control waits for that check. Unlock the store and choose **Check licence
now**, or leave the app open for it to retry. Once verified in this session,
the existing offline allowance continues if the store later becomes unavailable.
Copying the app's saved data to another computer does not activate that computer;
use your purchase key and the move controls instead.

Keep your computer's date and time correct. Moving the clock backwards does not
restart the trial or restore days already recorded against the current offline
allowance. If you correct a date that was far ahead, reconnect and choose
**Check licence now** to obtain a fresh allowance. Older test-build records may
also need this online check; your original trial start and purchase key are kept.

Keep a private copy of your purchase key or attachment for reinstalling. If
another computer has the licence, choose **Move licence here**, then confirm.
You can replace an active computer twice in a rolling 30 days; contact support
if you need help after that. The old computer loses access on its next successful
check, or when its offline allowance ends. To free a computer's place first,
choose **Remove licence from this computer** while online and confirm.
Removing a key does not refund a purchase or restart the trial. While a
licence is active the key field is hidden. To use a different key, choose
**Remove licence from this computer** first; the key field then returns.

A full refund or dispute revokes the licence. A computer stops paid access
when it receives that verified status, or when its existing offline allowance
ends. Settings and licence recovery remain available. If you stay offline
beyond the allowance, connect to the internet and choose **Check licence now**.
Signing out or deleting your Switchify account does not remove the local key.

If the trial or offline allowance has ended, the Licence section automatically moves focus between
buttons every 1.5 seconds. Any configured local switch selects the focused
button. Copy your key first, then choose **Paste and activate**. This recovery
mode controls only this section; it does not type or move the pointer in other
applications. For help with a direct purchase, contact info@theswitchify.app.

Using the mouse, pressing Tab, or typing in the key field pauses automatic
button scanning in the Licence section. Choose **Resume automatic button
scanning** when you want to use your local switches again.

The licence also lets you study, change and share the app. If you share it, changed or not, the licence sets out how you must make the source code available. A changed version you share must stay under the same licence. If people use your changed version over a network, you must offer them its source code. The [source code](https://github.com/switchifyapp/switchify-pc) is on GitHub. Read the licence for exactly what applies.

## No warranty

Switchify PC is provided as it is, without any warranty, as set out in sections 15 and 16 of the licence. Test it with the person who will use it before relying on it.

## Parts from other projects

Switchify PC includes work from other projects. Each part keeps its own licence. The word prediction parts include their licence files and notices in the installed app; the licences for the other parts are in each project's source code.

- **Word suggestions**: suggestions come from [TextSlinger](https://github.com/kdv123/textslinger). The files that run it are built by [switchify-prediction](https://github.com/switchifyapp/switchify-prediction/releases/tag/v0.10.2) and contain:
  - TextSlinger, MIT licence;
  - a small TextSlinger word model from the [Language Models for AAC](https://osf.io/ajm7t/) project, included with its authors' permission;
  - the larger word model, [GPT-Neo 125M](https://huggingface.co/EleutherAI/gpt-neo-125m) by EleutherAI, MIT licence;
  - a word list made from a [TextSlinger word model](https://zenodo.org/records/24264594) by Keith Vertanen, [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), cut down to common words with letters and apostrophes;
  - [PyTorch](https://pytorch.org), BSD licence and others, [transformers](https://github.com/huggingface/transformers), Apache License 2.0, and the other Python packages they need, each under its own licence;
  - on Windows, Intel oneMKL, which PyTorch includes, under the Intel Simplified Software License, and Intel's OpenMP runtime, which PyTorch uses, under Intel's End User License Agreement for Developer Tools;
  - on Windows, the Microsoft Visual C++ runtime files these need, under Microsoft's licence for redistributable files;
  - [KenLM](https://github.com/kpu/kenlm), GNU Lesser General Public License 2.1 or later, built from its unchanged source, which is included;
  - Python 3.12 from [python-build-standalone](https://github.com/astral-sh/python-build-standalone), Python Software Foundation licence, with libraries such as OpenSSL, libffi, SQLite and zlib under their own licences;
  - numpy, BSD licence, with OpenBLAS, LAPACK and GCC runtime libraries under their own licences.

  In the bundled `textslinger/runtime` folder, `notices/NOTICE.md` lists every part, and the licences for Python, KenLM, GPT-Neo and Intel's parts, and the Apache License for Python packages that ship none, are in `notices`. The licences for TextSlinger, numpy and the other Python packages, including their bundled libraries, are in each package's `.dist-info` folder.
- **Finding a setting**: the [Model2Vec potion-base-2M model](https://huggingface.co/minishlab/potion-base-2M) by Minish Lab, MIT licence, with vocabulary from [BAAI bge-base-en-v1.5](https://huggingface.co/BAAI/bge-base-en-v1.5), MIT licence. Its LICENSE and NOTICE ship beside the bundled find model in the app assets.
- **Typeface**: [Atkinson Hyperlegible Next](https://github.com/googlefonts/atkinson-hyperlegible-next) by the Atkinson Hyperlegible Next Project Authors for the Braille Institute, [SIL Open Font License 1.1](https://openfontlicense.org). The font files are part of the app, so it needs no internet connection to show them, and the licence ships beside them in the app assets.
- **Bluetooth on a Mac**: [corebluetooth-rs](https://github.com/doom-fish/corebluetooth-rs), MIT or Apache License 2.0.
- **Software libraries**: Switchify PC is built with [Tauri](https://tauri.app), [React](https://react.dev) and many open source Rust and JavaScript libraries. Each keeps its own licence.

Word suggestions come from the TextSlinger model. Any suggestion can sometimes be unsuitable or wrong.
