# Code signing policy

**The version from the Microsoft Store is signed by Microsoft. The releases on GitHub are not signed yet.** We are preparing an application to [SignPath Foundation](https://signpath.org/), which signs open-source programs for free. This page describes how signing works once they accept the project. Until then, compare your download with `SHA256SUMS.txt` of the release.

After that, signed releases use: free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/). Windows then shows "SignPath Foundation" as the publisher.

## What gets signed

- Our own programs: `spyglass.exe`, `spyglass-studio.exe`, `spyglass-recorder.exe` and `spyglass-plugin-worker.exe`
- The installer: `Spyglass-Capture-Setup.exe`

[GitHub Actions](../.github/workflows/release.yml) builds every release from the public source code in this repository. A file made on somebody's own computer is never signed. The uninstaller that the installer writes is not signed.

## Who does what

| Role | Who |
|---|---|
| Committers and reviewers | [mimo-code](https://github.com/mimo-code) |
| Approvers | [mimo-code](https://github.com/mimo-code) |

A committer reviews every change from somebody else before it is merged. An approver looks at every release and approves its signing by hand. Everybody with one of these roles must use multi-factor authentication for GitHub and SignPath.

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

The installer works for your own account and needs no administrator rights. It asks before it lets Spyglass start with Windows. Remove Spyglass in the Windows settings under **Apps**, **Installed apps**. Your captures, settings and history stay until you delete them.

## Report a problem

Does a signed file look wrong, or does it do something this page does not describe? [Report it in private](../SECURITY.md). You can also write to SignPath at support@signpath.io.
