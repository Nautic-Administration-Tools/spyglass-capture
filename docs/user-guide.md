# Spyglass Capture: user guide

**Test version.** Keep your current capture program installed. Close it while you test, because two programs cannot use the same key.

## Start

1. Run `Spyglass-Capture-Setup.exe`. It installs for your account only. Windows may warn about an unknown publisher, because this version is not signed.
2. Choose whether Spyglass should start when Windows starts.
3. Start **Spyglass Capture** from the Start menu, in the folder **Nautic Administration Tools**. A spyglass icon appears in the tray, next to the clock. Click it to open the window of Spyglass.

The first time, this window shows your key and a button to try it.

**Without installing:** unzip the portable copy to a folder of your own, for example `Documents\Spyglass`, and start `spyglass.exe`.

To change the start with Windows later, right-click the tray icon and choose **Start with Windows**, or use the first switch in **Settings**. It then waits in the tray, without a window.

If the Print Screen key is taken, Spyglass says so and offers another key.

## The tray icon and the help

Right-click the icon next to the clock. The menu has every capture, **Record a video**, **Record audio**, the window of Spyglass, the editor, the history, the settings, background work, **Help**, the log folder, **Start with Windows** and **Quit**.

**Help** opens this guide as a page with a search, without the internet. You find it in the tray menu, in the window of Spyglass, in the bar at the top of a capture and in the editor. Beside it in the window of Spyglass is **Buy me a coffee**.

## Capture

| Key | Captures |
|---|---|
| Print Screen | An area you drag, or a window you click |
| Alt + Print Screen | A window |
| Ctrl + Print Screen | The full screen |
| Shift + Print Screen | The same area as last time |

Press the key, drag, and let go. The picture is copied and saved, so you can paste it at once with Ctrl + V. **Esc** or a right click cancels. The capture also stops when you switch to another program.

The bar at the top of the screen also has All screens, Delay and Copy text. The tray icon offers the same.

A small panel then offers Copy, Edit, Save as, Share and Pin. Pin keeps the picture on top of your other windows. The panel goes away by itself, and your capture stays in the history.

Captures are saved in `Pictures\Spyglass`.

### Change a key

Open **Settings**, go to **Keys** and choose **Change** beside the key. Then press the new key. When another command, Windows or another program already uses it, Spyglass says so before anything changes.

Recordings have keys too, but none is set at first: **Record a video** and **Start or stop audio at once**. Turn on **Advanced** for **Record audio**, which opens the window with the sources, and **Stop recording**.

## Record a video

1. Choose **Record a video** in the tray menu or the home window, or press the capture key and then **V**.
2. Drag an area or click a window. **F** records a whole screen.
3. Choose how to record, and then **Record**. Spyglass remembers your choices.
4. After a countdown the recording starts. A small bar shows the time, with **Pause**, **Stop** and **Discard**.

Press the capture key, choose **Stop** or use **Stop recording** in the tray menu to finish. The panel then offers **Edit** (which shows it in the editor), **Play**, **Show in folder** and **Copy**. The video is an MP4 file (H.264 and AAC) in the folder for captures.

- Before the recording you choose the sound, the webcam, the quality, the pictures a second, the largest size, the mouse pointer and the countdown. Turn **Show this before every video** off to skip that window.
- **Webcam** puts your camera in a small box in a corner of the video. It is off until you turn it on, and the camera starts only after **Record**. The box is in the video, not on your screen.
- The bar and the red frame are not in the video.
- A window is recorded as the part of the screen where it was. Do not move it, and keep other windows off it.
- One screen at a time. A larger choice keeps the screen with most of it. Very large screens are scaled down to fit 4096 x 2304.
- The sound of the computer is recorded. The microphone is off until you turn it on. Choose other sources under **Settings**, **Advanced**, **Sound in videos**.
- The graphics card makes the video when it can. If videos look wrong or fail, turn off **Use the graphics card for videos** under **Settings**, **Advanced**. The processor then does the work.
- A locked screen or a changed monitor layout stops the recording and saves it. Quitting does the same.

## Record audio

Record as many sources as you like at the same time, for example your microphone and Teams.

**Tell the other people in a conversation, and ask whether they agree.** Teams does not tell them that Spyglass records.

1. Choose **Record audio** in the tray menu or the home window.
2. Tick what to record. The bar beside each source moves when there is sound.
3. Choose **Start recording**. You can close the window.

A small bar shows the time and the level of each source, with **Pause**, **Stop** and **Discard**. Drag it where you like. Captures and videos do not stop the audio, and neither does a locked screen. Quitting stops and saves it.

- For a Teams call, tick **My microphone** and **Teams**. Then other programs are not recorded.
- Do not tick **All sound of this computer** together with a program. You would hear that program twice.
- A program that does not run yet is recorded from the moment it starts.
- When you plug in a headset, **My microphone** and **All sound of this computer** follow it.
- With loudspeakers, your microphone also hears the others. Use a headset for a clean recording.
- **Also keep each source in its own file** puts one file for each source in a folder beside the recording.

The recording is an M4A file in the folder for captures. It is also in the bar of the editor and in the history.

## Turn speech into text

Spyglass writes down what is said in a recording, on your own computer. It knows Dutch, German, French, Spanish, English and Italian.

- **One recording:** click it in **Recent captures** or the history and choose **Transcribe**.
- **Every recording:** turn on **Write a transcript afterwards** in the window **Record audio**, or in the choices before a video. Spyglass remembers it. The same switches are in **Settings**, **Text and AI**.

The first time, Spyglass asks to download a speech model. You see its name, size and licence first. After that no internet is needed. A notice tells you when the transcript is ready. You can go on working or close the window in the meantime.

- **A name from what was said:** the recording gets its date, its time and a short title, such as `2026-12-26 14.05 Berth plan for Friday`. **Undo name** in the history gives the earlier name back. Turn it off with **Name recordings after what was said**.
- **Who said what:** record with **Also keep each source in its own file**. Then each line starts with its source, for example **My microphone** or **Teams**. Voices from the same source are not told apart.
- **Click a time** beside a line to hear it. **Correct text** changes a line, and **Looks right** marks the transcript as checked.
- **Save transcript as** writes text, Markdown, JSON, XML or subtitles (SRT, VTT). To keep a copy of every transcript in another folder, set **Also save transcripts somewhere else**.

| Speech model | Download | Choose it when |
|---|---|---|
| Parakeet TDT 0.6B v3 | 0.7 GB | Nearly always. It is the fastest and finds the language itself. |
| Whisper small | 0.4 GB | You want a small download, or want to choose the language. |
| Whisper large-v3-turbo | 1.0 GB | You do not mind waiting longer. |

A transcript can hold mistakes, mostly in names and numbers. Listen again before you rely on it.

## Edit a sound recording

Click an audio recording in the editor. You see its sound waves.

1. Drag over the part you mean, or type the times under the waves.
2. Choose **Delete** to cut it out, or **Keep only this**. **More** offers **Cut**, **Copy**, **Paste**, **Silence**, **Louder**, **Softer**, **Fade in** and **Fade out**.
3. Choose **Save as a new recording**, or **Overwrite** to change this one. The transcript is cut along with the sound.

After **Overwrite**, the version before is in the recycle bin. Files of the separate sources keep the whole sound, so they move to a folder with "(before editing)" in its name.

**Space** plays and pauses, **Delete** cuts, and Ctrl + Z undoes.

## Read pictures and PDF files

Open a picture and choose **Text and tags**, or choose one or more captures in the history.

- **Get the text** reads everything, with headings, tables and page numbers where they can be seen. In a PDF, Spyglass takes the text that is in the file and reads only the pages without text as a picture.
- **Describe and tag** suggests a title, a category, a description, the name of the program and tags. This needs the vision model (3.0 GB to download, and about 5 GB of memory while it works).

Change what is wrong, and choose **Looks right**. Spyglass never overwrites your corrections. The history finds all text and tags, and filters by tag, by category and by **To check**: the results that Spyglass is not certain about.

Pages that were scanned sideways or upside down are turned first.

**Quick** reading takes seconds and uses Windows, which reads print only. When the vision model is downloaded and there is enough free memory, it reads the handwriting on scans and photos too, which takes about ten seconds for each piece. Handwriting is marked **To check**, and so is a page where something was not read. **Careful** reading uses the vision model, gives better tables, and can take minutes for each page. Windows reads the languages that are installed in Windows.

### In Explorer

Right-click a picture, PDF, sound or video file and choose **Spyglass**. On Windows 11 it is under **Show more options**. Turn the menu on or off with **Spyglass in the right-click menu of Explorer**.

The result comes beside the file as Markdown, JSON or XML, for example `invoice.pdf.md`. Choose which one in **Settings**, **Text and AI**. The formats are explained in [ai-files.md](ai-files.md). Your own files are never replaced.

### Folders that convert themselves

With **Folder rules** you tell Spyglass how to read the files in one folder, for example delivery notes.

1. Choose **Settings**, **Text and AI**, **Convert new files by the rules of their folder**, and add a folder.
2. Say which files it is about and give a short explanation. Add the values you need, such as `ship`, `date` or a table of `articles`.
3. Choose **Try** with one file. Correct what is wrong and choose **Use as an example**. Up to five examples go along with every file.
4. Save. New files in the folder are then converted by themselves while Spyglass runs.

This is how you teach Spyglass your files. The model itself does not change: it gets your explanation and examples each time. When a value that you need is not found, it stays empty and the file is marked **To check**.

The rules are in the file `spyglass-rules.toml` in that folder, so you can copy them to another folder.

## Read new captures by themselves

1. Choose **Settings**, **Text and AI**.
2. At **Read new captures by themselves**, choose **Get the text**, or **Text, description and tags**.
3. For videos and audio recordings, turn on **Write a transcript of videos** or **Write a transcript of audio recordings**. They get a transcript, but no description or tags.

This works for what you capture from then on. **Read the captures I already have** adds the files in your capture folder that were not read yet. They are read on your own computer, never by an online service.

**Speed of work in the background** says how much of the processor this may take. **Quiet** uses only time that nothing else needs.

## Work in the background, and memory

**Background work** shows what runs, what waits and what is in memory. You can pause it, stop one file or try again.

- One file is done at a time. When the work is done, the models leave the memory at once. To do many files one after another with pauses between them, set **Keep a model ready after use** to a few minutes.
- Choose how much of the processor it may take: **Quiet**, **Balanced** or **Full speed**. There is one choice for what you ask for and one for work in the background.
- Background work waits on battery, while you record a video, and while there is not enough free memory.

## Use ChatGPT or Claude

Spyglass reads everything on your own computer unless you change that in **Settings**, **Text and AI**, **Online**. When you choose an online service, Spyglass sends it the pictures, pages or text that you ask it to read or describe. The service then handles them by its own terms. Sound is never sent, and work that starts by itself stays on this computer unless you allow it apart.

| You have | How it works |
|---|---|
| A ChatGPT plan | Install the Codex program of OpenAI and choose **Sign in with the Codex program**. Spyglass uses it with your plan and never sees your password. |
| A Claude plan | Let Claude work with Spyglass: choose **Connect Claude or another assistant**. Then ask Claude, for example, to read and describe the captures that wait. It uses your own Claude plan. |
| A key of the Claude API | Paste the key in the settings. This is paid per use, apart from a Claude plan. It is kept in the password store of Windows. |

Why a Claude plan cannot be used from inside Spyglass: Anthropic does not allow other programs to use the sign-in of a Claude plan. Claude may use Spyglass, so it works that way round.

## Let an AI assistant use Spyglass

Claude, Codex and other assistants can search your captures, take a screenshot, start a recording or correct tags. It is off until you turn on **Let AI assistants use Spyglass**, and each kind of action has its own switch. See [agents.md](agents.md).

## The editor

Choose **Edit** after a capture, or open the editor without one from the home window.

- At the top: **History**, **Open file** (Ctrl + O), **New capture**, **Settings**, **Coffee**, the drawing tools, and **Copy**, **Save as**, **Overwrite** and **Share**.
- At the right: two tabs. **Properties** has ready-made quick styles, colour, thickness and other settings of the tool or the chosen shape, and **Effects**. **Text and tags** reads and describes the picture, and holds its tags. In a narrow window, choose **Properties** to see them.
- At the bottom: **Recent captures**, your whole history with the newest at the left. Scroll with the mouse wheel or the bar. Click a capture to open it. A right click (or Shift + F10) offers **Copy**, **Show file** and **Delete**. A video or audio recording shows in the place of the picture, with **Play**, **Show in folder** and **Copy file**. Search for a name, a program, a tag or a word in the text (Ctrl + F), and press Enter to open the first one. Show only **Pictures**, **Videos** or **Audio** with the filter. **Hide** removes the strip until you close the window.

To work on a picture you already have, choose **Open file**, drop it on the window, or copy it and press Ctrl + V. Spyglass makes its own copy as a new capture, so your file does not change. PNG, JPEG, WebP, BMP and GIF (first frame) work.

Your edits are saved before another capture takes the place of this one.

Choose a tool and draw. Your changes are saved by themselves, and you can still change them later.

**Hide** covers private details with a solid block. Nobody can remove that block from a picture that you copy, save or share. Blur and pixelate are not safe for secrets.

**Your original file in `Pictures\Spyglass` does not change. It still shows what you hid.** So do not send that file. Use Copy, Save as or Share.

**Overwrite** puts the finished picture in the place of the original, and what you hid is gone from that file. You can no longer move or remove the shapes in it. The version before goes to the recycle bin, where it still shows what you hid. Restore it to get the picture and its shapes back. For a picture that you opened from another folder, Overwrite changes the copy in Spyglass. Use Save as to replace your own file.

An effect makes a new capture. The one you started with stays as it was.

## Find a capture again

Choose **History** in the editor, the home window or the tray. It is a window of its own. Search for a title, a program or a file name, or choose a date. Show one type only, or group the captures by day, month or type. Choose a capture to copy, edit or share it. **Edit** or a double click opens it in the editor. **Add to favourites** makes it easy to find. **Delete** moves the file to the recycle bin. You can also remove it from the history and keep the file. Either way, the text and tags that were read from it are deleted too.

**Delete several captures:** choose them with Ctrl or Shift and press **Delete**. **Clean up old...** does the same for everything older than a number of months (18 to start with), without the favourites. Documents and the separate files of recordings stay where they are.

**Files that you delete yourself:** every two weeks Spyglass removes from the history the captures whose files you deleted or moved in Explorer, with what was read from them. It does this in the background at low priority. Favourites stay, and so does everything on a disk or network share that is away. If you moved a file, choose **Find file** before that, so the capture stays.

## Share

For an email or a chat, choose **Copy** and paste the picture there.

**Share** sends it to a destination: a folder, a website or a server. The first time, you choose one. Nothing leaves your computer until you choose Share, and Spyglass asks before it first sends something to a server.

To add a ShareX `.sxcu` file or a Spyglass plugin, open **Settings**, then **Plugins**, and choose **Add from file**. Spyglass shows where it sends your pictures before you add it.

## Use the keyboard

Every window works without a mouse. **Tab** goes to the next control, and **Enter** or **Space** uses it. **Ctrl + W** closes a window. **Esc** cancels what you are doing, but never closes a window with your work.

| In the editor | Does |
|---|---|
| V, A, B, T, S, H, X, P, C | Select, Arrow, Box, Text, Step, Highlight, Hide, Pen, Crop |
| Enter | Places the shape in the middle, or changes the chosen text |
| Page Down, Page Up | Chooses the next or previous shape |
| Arrow keys | Move the chosen shape. With Shift: faster. With Ctrl: change its size |
| Delete | Removes the chosen shape |
| Ctrl + Z, Ctrl + Y | Undo, redo |
| Ctrl + C, Ctrl + S | Copy the picture, save it as another file |
| Ctrl + V | Pastes the copied shape, or else a copied picture as a new capture |
| Ctrl + O | Open a picture from a file |
| Ctrl + F | Search your captures |

In **Recent captures**, **Tab** reaches the strip. Left, Right, Home and End choose a capture and **Enter** opens it.

In the history, use the arrow keys to choose a capture. **Enter** edits it and **Delete** asks what to do with the capture.

## Report a problem

Right-click the tray icon and choose **Open log folder**. Send the files with your report. They hold times, error codes and screen sizes. They never hold window titles, file names, text or links.

## Support Spyglass

**Coffee** in the editor opens a page about Spyglass, with what is new in your version.

Spyglass is free. A tip on [Ko-fi](https://ko-fi.com/mimocode) pays for time and costs. You find the same link at the bottom of **Settings**. You get nothing extra for it.

## Known limits of this test version

- No scrolling capture, presets, GIF or trimming of videos yet.
- Reading with ChatGPT or with a key of the Claude API was not tried with a real account.
- Two people who speak through the same source are not told apart.
- The vision model needs a computer with 16 GB of memory or more. It uses the graphics card when it can, and works without one too.
- Recording sound of real devices and of Teams was not tried yet. Make a short test before an important call.
- Save as may open slowly.
- It was not tried with several monitors.
- A proxy that asks for a Windows login does not work.

## Remove

**Installed:** choose **Uninstall** in the Windows settings, under **Apps**, **Installed apps**. Your settings and history stay in `%LOCALAPPDATA%\Spyglass Capture`. Delete that folder yourself if you do not need them.

**Portable copy:**

1. Right-click the tray icon. Turn off **Start with Windows** if it is on, then choose **Quit**.
2. Delete the folder of Spyglass. Your settings and history are in it, in `spyglass-data`.

These stay on your computer:

- Your captures, in `Pictures\Spyglass`.
- Passwords and API keys that you entered for a destination, in Windows Credential Manager under `SpyglassCapture`.
- If you let Spyglass take the Print Screen key from Snipping Tool, that key no longer opens Snipping Tool. Turn it on again in the Windows settings, under **Accessibility**, **Keyboard**.
