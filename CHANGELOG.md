# Changelog

Spyglass Capture is in beta. The app from the Microsoft Store is free while it is in beta. A release can contain changes that break something.

## 0.6.0 beta

- **Beta:** Spyglass is out of alpha. The version is in every window title, in the window of Spyglass, the editor, the settings and the help.
- **In the [Microsoft Store](https://apps.microsoft.com/detail/9PJJ0XS1B1SF).** The ready-made app comes only from there, and updates by itself. It is free while it is in beta and will cost money afterwards. See the user guide for what differs.
- **GitHub holds the source code only**, without installers or zip files. You can still build Spyglass yourself, and use, change and share it under the GNU General Public License.
- **Report an AI result** in the settings, under **Text and AI**.
- The manual was checked against the program and brought up to date.

## 0.5.0 alpha

Released on 26 December 2026.

- **Delete the audio and keep the transcript** of a recording, or of many at once with **Clean up...** in the history. The filter **Transcripts** finds what is left.
- **Who speaks:** a transcript says **Speaker 1**, **Speaker 2** and so on. Give a speaker a name, and Spyglass knows the voice in the next recording. Voices stay on your computer, and you can forget them in the settings. This needs a download of 33 MB, once.
- **A notice that a file is done** closes by itself after 30 seconds. A failure stays until you close it.
- **Show in editor** is the main way to open a recording, video or document, from the panel, the notices and the history.
- **Help:** a manual with pictures and a search, from the tray menu, the capture bar and the editor.
- **Delete several captures** at once in the history, or everything older than a number of months (18 to start with). Favourites stay when you delete by age.
- **Deleting takes the text and tags with it.** What was read from a capture no longer stays on the disk.
- **A tidy history:** every two weeks Spyglass removes, in the background at low priority, the captures whose files you deleted or moved in Explorer. Favourites stay.
- **Coffee** in the editor opens a page about Spyglass with these notes.
- **Fixed:** a recording sometimes did not open, with the message that the history could not be used now.

## 0.4.1 alpha

Released on 26 December 2026.

- **Read the captures you already have**, under Text and AI, and a **Settings** button in the editor.
- **A link for tips** on Ko-fi, at the bottom of the settings.
- **Transcripts** of audio and video on your own computer, in Dutch, German, French, Spanish, English and Italian, with Parakeet TDT 0.6B v3 or Whisper. A notice says when one is ready, and the recording gets a name with date, time and subject.
- **Text of pictures and PDF files** with headings, tables and page numbers, and **descriptions, categories and tags** by a vision model on your computer. You can correct everything, and the history finds it.
- **A sound editor** in the editor window: cut, copy, silence, louder, softer and fade.
- **Spyglass in the menu of Explorer**, and **folder rules** that convert new files to Markdown, JSON or XML.
- **AI assistants** such as Claude and Codex can use Spyglass, off until you allow it. Reading with your ChatGPT plan or a key of the Claude API is possible too.
- **Overwrite** in the editor, for pictures and sound recordings. The version before goes to the recycle bin.
- **Search in the editor** by name, tag and text, and **Text and tags** as a tab in the side bar.
- Scans that lie sideways or upside down are turned before they are read, tables keep their columns better, and handwriting is read by the vision model.
- Models use memory only while they work.
- Recordings show inside the editor. Filters for pictures, videos and audio, and groups by day, month and type in the history.
- A webcam in a corner of a video, and choices before each video.
- A shortcut says what already uses it while you choose it.
- Captures show much sooner in the editor, and opened windows come to the front.
- The recorder and the plugin worker show their name and version in the file properties.
- Releases can be signed once SignPath Foundation accepts the project. See the [code signing policy](docs/code-signing.md).

## 0.4.0 alpha

The first public release, as part of Nautic Administration Tools (NAT).

- A Windows installer for your own account, without administrator rights. It asks whether Spyglass should start when Windows starts, and adds Spyglass and its editor to the Start menu under **Nautic Administration Tools**.
- The programs start on a Windows without the Visual C++ runtime.

## 0.3.1

- Video recording uses the graphics card and takes far less processor time. **Settings**, **Advanced** has a switch to turn that off.
- Recordings start right after the countdown, and long ones are ready much sooner.

## 0.3.0

- **Record audio** from any number of sources at once, such as your microphone and Teams.
- Keys for recordings.
- **Start with Windows**, in the settings and in the tray menu.

## 0.2.0

- An editor that opens on its own, with your history in a bar at the bottom.
- Video recording.

## 0.1.0

- Capture, editor, history, sharing and plugins.
