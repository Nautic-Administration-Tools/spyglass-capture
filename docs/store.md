# The Microsoft Store

For the maintainer. The Store is the only place where we offer a ready-made Spyglass. GitHub has the source code and never a release or a built file. The product is in [Partner Center](https://partner.microsoft.com/dashboard/products/9PJJ0XS1B1SF/overview), and its page will be https://apps.microsoft.com/detail/9PJJ0XS1B1SF.

## Make the package

```powershell
pwsh scripts/package.ps1   # the programs
pwsh scripts/store.ps1     # the package, in dist\store
```

- **Signing:** none by us. The Store signs the package after certification. Windows refuses the file from `dist\store` itself, because it is not signed.
- **Version:** the Store refuses a version that starts with 0 and keeps the last number for itself. So 0.6.0 becomes 1.6.0.0, and 1.0.0 will be 2.0.0.0.
- **Identity:** the name and publisher in `installer/store/AppxManifest.xml` come from **Product identity** in Partner Center. Never change them.
- **What differs in the package:** `store.txt` beside the programs switches it. See `from_store` in `crates/spyglass-core/src/paths.rs`.

## Price

Free while in beta, paid afterwards. The price is not decided.

Before the price goes above zero:

1. **Check the account.** Microsoft says that an individual account is for work "not in relation to their business, trade, or profession", and that it [cannot be changed into a company account](https://learn.microsoft.com/en-us/windows/apps/publish/partner-center/open-a-developer-account). Ask the support of Partner Center whether this account may sell a paid app. In the Netherlands, ask the Belastingdienst or an adviser about income tax and VAT.
2. **Fill in the payout and tax details** in Partner Center, under the account settings.
3. **Ask support what happens to people who got it free.** The pages of Microsoft do not say it.
4. **Choose a price and a trial** under **Pricing and availability**. A [trial](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/msix/price-and-availability) can last 1, 7, 15 or 30 days or have no end. Microsoft names a [fee of 15%](https://learn.microsoft.com/en-us/windows/apps/publish/publish-your-app/why-distribute-through-store) for apps that are not games.
5. **Change the texts** that say Spyglass is free while in beta: `about.rs` and `settings.rs` in `crates/spyglass-app/src`, `README.md`, `CHANGELOG.md`, `docs/user-guide.md` and the description below.

The GPL allows selling. It also allows everybody to build Spyglass and to share or sell what they built. So people pay in the Store for the ready-made, signed app with its updates, and not for the right to use it. The source code of every version in the Store must be on GitHub: push the commit and a tag `v<version>` when you submit. A tag publishes nothing.

## Intune

**Only while Spyglass is free.** When the app is public in the Store, add it in Intune under **Apps**, **Windows**, **Add**, **Microsoft Store app (new)**, and search for "Spyglass Capture" or the ID `9PJJ0XS1B1SF`. Choose **User** as the install behavior. Updates come by themselves.

Intune [does not support paid apps](https://learn.microsoft.com/en-us/intune/app-management/deployment/add-microsoft-store) from the Store. After the beta, a company can add the installer that `scripts/package.ps1` makes as a Win32 app, with `Spyglass-Capture-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /STARTUP=yes` in the user context. That file is not signed, so a company that blocks unsigned programs must sign it with its own certificate.

## The page in the Store

**Price:** free while in beta, see [Price](#price). **Category:** Productivity. **Name:** "Spyglass Capture", without "Beta", because the Store does not allow such words in a name.

**Privacy policy:** https://github.com/Nautic-Administration-Tools/spyglass-capture/blob/main/docs/code-signing.md#privacy-policy

**Website:** https://github.com/Nautic-Administration-Tools/spyglass-capture

**Support:** https://github.com/Nautic-Administration-Tools/spyglass-capture/issues

### Short description

> Press a key, drag, paste. Screenshots, video and audio for Windows, with an easy editor and a history you can search.

### Description

> Beta version: Spyglass Capture is free while it is in beta. Buy me a coffee if you really like it.
> Things can still change or go wrong, so keep your current capture program until you trust this one.
>
> Capturing, editing and recording work without anything extra. Transcripts, careful reading and descriptions need parts from other makers (speech and vision models and the programs that run them, 33 MB to 3 GB each). Spyglass shows the name, size and licence, and downloads them only after you agree. Descriptions, tags and names are made by generative AI and can be wrong.
>
> Press Print Screen, drag around what you want to show, and paste it. That is all you need to know to start.
>
> CAPTURE
> An area, a window, one screen or all screens, also after a delay. Copy the text from a picture or a program. Keep a capture on top of your other windows.
>
> EDIT
> Arrows, boxes, text, numbered steps, highlights and crop, with ready-made styles. Hide covers private details with a solid block that nobody can remove from the picture you share. Your whole history is in a bar under the picture.
>
> RECORD
> Video of an area, a window or a whole screen, with the sound of the computer, your microphone and a webcam if you want. Audio from several sources at the same time, for example your microphone and a meeting app, in one file or one file for each source. Tell the people you record, and ask whether they agree.
>
> FROM SPEECH TO TEXT, ON YOUR OWN COMPUTER
> Transcripts in English, Dutch, German, French, Spanish and Italian. Spyglass tells speakers apart and can give a recording a name from what was said. Cut and clean up sound in the sound editor. Keep the transcript and delete the audio when you no longer need it.
>
> READ PICTURES AND PDF FILES
> Text with headings, tables and page numbers, as Markdown, JSON or XML. Folder rules convert new files by themselves.
>
> FIND IT AGAIN
> Search the history by title, program, date, text or tag.
>
> PRIVATE BY DEFAULT
> No account, no advertising and no usage data. Nothing leaves your computer until you choose Share, turn on an online service or connect an AI assistant.
>
> GOOD TO KNOW
> The vision model for descriptions and careful reading needs a computer with 16 GB of memory or more. Not there yet: scrolling capture, GIF and trimming of videos. Spyglass is open source under the GNU General Public License, version 3, and is part of Nautic Administration Tools. It has no connection with the makers of other programs. A tip on Ko-fi is welcome and gives you nothing extra.

### Features

- Press Print Screen, drag and paste
- Arrows, text, steps, highlights and crop
- Hide private details with a solid block
- Record video with sound and webcam
- Record several sound sources at once
- Transcripts on your own computer, with speakers
- Copy text from pictures, screens and PDF files
- A history you can search by text and tag
- Light and dark theme, and full keyboard control
- No account, no advertising, no usage data

### Search terms

screenshot, screen capture software, screen recorder, annotate, transcript, ocr

### What is new

> The first version in the Microsoft Store: Beta 0.6.0.

### Notes for certification

> Spyglass Capture is a desktop program that waits in the tray. Start it from the Start menu: its window opens. Choose "Capture an area", drag, and a small panel offers Copy, Edit, Save as, Share and Pin. No account is needed.
>
> runFullTrust: this is a Win32 program written in Rust. It needs global hotkeys, a tray icon, screen capture with Windows.Graphics.Capture and GDI, and Media Foundation to write videos.
>
> graphicsCaptureWithoutBorder: Spyglass draws its own red frame and a bar with the time around every recording, so the yellow border would be in the way.
>
> Microphone and webcam are off until the user turns them on.
>
> Downloads (policy 10.2.2 to 10.2.4): only after the user agrees in a window with name, size and licence, Spyglass downloads speech and vision models from huggingface.co, and sherpa-onnx, llama.cpp and PDFium from their releases on github.com. Address, size and SHA-256 are fixed in the program, and nothing runs when they differ. They are needed only for transcripts, descriptions and careful reading. To test: open a recording and choose Transcribe.
>
> Generative AI (policy 11.16): titles, descriptions and tags of the user's own files, made by a model on the computer. Settings, Text and AI has "Report an AI result". Online services are off until the user chooses one, enters an own account and agrees to what is sent.
>
> Donations (policy 10.8.2): "Buy me a coffee" opens ko-fi.com/mimocode in the browser. It is voluntary, and the user gets nothing in return.

### Screenshots

`scripts/store-pictures.py` puts the pictures of the guide on a background of 1920 x 1080, in `dist\store\pictures`. All content in them is made up.
