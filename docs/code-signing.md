# Signing and privacy

**The ready-made Spyglass Capture comes only from the Microsoft Store, and Microsoft signs it.** The Store version is not public yet. GitHub holds only the source code.

## What is signed

- **From the Microsoft Store:** Microsoft checks the package and signs it. Windows refuses a package that was changed after that.
- **What you build yourself:** it is not signed. Windows can warn about an unknown publisher, and a computer of your work can refuse it.
- **From anywhere else:** we offer no other ready-made version. The [licence](../LICENSE) lets anybody build and share Spyglass, but we have not checked those files.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

Spyglass sends no usage data and does not look for updates. When you choose **Share**, it sends the capture to the folder or server that you set up, and the privacy policy of that server applies. A plugin for sharing works in the same way. Models for transcripts and descriptions are downloaded from GitHub and Hugging Face only after you agree. When you turn on an online service (ChatGPT or the Claude API), Spyglass sends it the pictures, pages and text that you ask it to read. An AI assistant that you connect can send what it reads to its own service.

### What Spyglass handles, and where it stays

- **Captures, recordings and what is read from them** (text, transcripts, descriptions, tags) stay on your computer, in your capture folder and the data folder of Spyglass. The makers never receive them.
- **Microphone, webcam, screen and the sound of programs** are used only while you capture or record.
- **Voice prints** are made only when you give a speaker a name with **Remember this voice** on. They stay on your computer, are never sent, and you can forget each one or all of them in the settings. Ask the people you record whether they agree.
- **Passwords and keys** that you enter are in Windows Credential Manager.
- **You decide:** delete captures and what was read from them in the history, and turn off an online service or an assistant in the settings at any time. An online service gets nothing until you choose it and agree.

Questions about privacy: open an [issue](https://github.com/Nautic-Administration-Tools/spyglass-capture/issues) without private details, or write [in private](../SECURITY.md).

## Changes to your computer

**The version from the Microsoft Store** installs for your own account. It starts with Windows only after you turn that on. When you remove it, Windows also deletes its settings, history and downloaded models. Your captures stay in your capture folder.

**An installer that you build yourself** also works for your own account and needs no administrator rights. It asks before it lets Spyglass start with Windows. When you remove Spyglass, your captures, settings and history stay until you delete them. Downloaded models are deleted.

Remove either version in the Windows settings under **Apps**, **Installed apps**.

## Report a problem

Does the version from the Store look wrong, or does Spyglass do something this page does not describe? [Report it in private](../SECURITY.md).
