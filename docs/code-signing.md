# Code signing policy

**The releases are not signed yet.** We are preparing an application to [SignPath Foundation](https://signpath.org/), which signs open-source programs for free. This page describes how signing works once they accept the project. Until then, compare your download with `SHA256SUMS.txt` of the release.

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

## Changes to your computer

The installer works for your own account and needs no administrator rights. It asks before it lets Spyglass start with Windows. Remove Spyglass in the Windows settings under **Apps**, **Installed apps**. Your captures, settings and history stay until you delete them.

## Report a problem

Does a signed file look wrong, or does it do something this page does not describe? [Report it in private](../SECURITY.md). You can also write to SignPath at support@signpath.io.
