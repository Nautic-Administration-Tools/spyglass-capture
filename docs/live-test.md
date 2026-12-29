# Live test

What only a person at a real screen can check. Send the log folder with a report: choose "Open log folder" in the tray (from version 0.1.1).

## One monitor

1. Press Print Screen, drag an area, and paste it in another program. Esc must cancel.
2. Keep typing in another program while the panel is open. The panel must not take the keyboard.
3. Edit, draw an arrow, hide something, choose Copy, and paste.
4. Save as: how long does the window take to open, and does it come to the front?
5. Capture a window that is partly covered by another one.
6. Start a delayed capture and lock the PC. You should see a message and get no black picture.
7. End `spyglass.exe` in Task Manager right after a capture, then start it again. The capture must still be there.
8. End the studio in Task Manager while editing. The edit must be offered again.
9. Quit and start again at once.
10. With only Home open, start a capture from it and press Edit in the panel. The editor must open.
11. Open a second studio window and minimize it. Close it from the taskbar, and try again with Quit in Home.
12. Open the overlay and leave it without the keyboard: right click, then again by switching to another program. It must close each time.
13. Take several captures while other programs run. A capture must not be cancelled by itself.
14. With a touch screen or pen: drag an area and press the buttons of the panel.

## Video

Play something with sound on this computer while recording. Speak only when the microphone is on.

1. Record an area for 20 seconds. Play the file in the Windows media player. Picture and sound must match, and the player must show the length and allow seeking.
2. The bar and the red frame must not appear in the video. Check the pointer is there, and whether Windows shows a yellow border.
3. Pause for 10 seconds, resume and stop. The pause must be gone from picture and sound.
4. Turn the microphone on and speak. Then disable all microphones and record again: a message says so.
5. Silence for 10 seconds, then sound. It must come at the right moment.
6. Record a window, a full screen (**F**) and an area on a second screen with other scaling.
7. While recording: press the capture key. Again: lock the screen. Again: quit from the tray. Each gives a playable file.
8. End `spyglass.exe` in Task Manager while recording: the file must be completed. End `spyglass-recorder.exe`: the panel says it stopped early.
9. In the window before a video, turn the webcam on. The box must be in the chosen corner, move smoothly and not be mirrored. The light of the camera must be off before **Record** and after **Stop**.
10. Record with the webcam while another program uses it, with the camera blocked in the Windows privacy settings, and unplug it while recording. The video goes on and a message says why.
11. Record at 60 pictures a second, at 720p, with each quality, and without the pointer.
12. Copy the video and paste it into a folder. Try **Play** and **Show in folder**.

## Audio

Tell everybody in a call before you record it.

1. Choose **Record audio** in the tray. Tick your microphone and Teams. Speak: its meter moves. Play something in Teams: the other meter moves, and other apps do not move it.
2. Record a test call for two minutes. Both sides must be clear, in step and equally loud. Skip through the file in the player.
3. Start the recording before Teams runs. A message says it is missing, and it is recorded from the moment it starts.
4. Plug in a headset during a recording, and pull it out again. The recording goes on with the new device.
5. Take a screenshot and record a video during an audio recording. Neither may stop it, and the bar is in none of them.
6. Lock the PC for a minute. The audio goes on.
7. Record for an hour. Watch the memory of `spyglass-recorder.exe`.
8. Turn on separate files: each source has its own file, and they start at the same moment.
9. Set a key for starting and stopping at once, and use it from another program.

## Text, transcripts and assistants

Use files that hold nothing private.

1. Record audio for a minute with **Write a transcript of audio recordings** on. A notice says that the transcript is ready. The recording has a name with date, time and subject. **Undo name** gives the earlier name back.
   Do the same with a conversation of two or three people who agree to it, and choose **Transcribe** once so that the models for speakers are downloaded. Each line must have the right speaker. Name everybody, record them again, and see whether the names come by themselves. A stranger must stay **Speaker 1**. Then forget all voices in the settings.
2. Open that recording in the editor. Play it, click a time in the transcript, cut a piece out and save. The original must be unchanged, and the new one must sound right at the cut.
   Do it again with **Overwrite**. The recording is shorter now, and the version before is in the recycle bin. Restore it: it must play as before. Do the same with a picture in which you hid something, and look whether its shapes are back.
3. Transcribe a recording while it plays. It must get its name after the player stops, or keep its name when the player holds it for longer than a few seconds.
4. In Explorer, right-click a picture, a PDF and a sound file, and choose each entry under **Spyglass** (**Show more options** on Windows 11). The outcome comes beside the file. Try several files at once, and a folder on a network.
5. Turn the menu off. It must be gone at once.
6. Watch a folder and drop three files in it at the same time, one of them large. Each is converted once. Restart Spyglass: nothing is converted again.
7. Watch the memory in Task Manager. While a model works, `spyglass-ai.exe` or `llama-server.exe` is large. Afterwards both must be gone.
8. Work with **Quiet**, **Balanced** and **Full speed** while you use another program.
9. Pull the plug of a laptop during background work, and record a video during it. The work waits, and goes on afterwards.
10. With your own ChatGPT plan and the Codex program: turn on the online service and read one picture. Do the same with a key of the Claude API.
11. Connect Claude through **Connect Claude or another assistant**. Ask it to find a capture, to take a screenshot and to change a tag, with each switch on and off.

## Audio deleted, transcript kept

1. Record with separate files and a transcript. Choose **Delete audio file**. The audio file and the separate files are in the recycle bin. The transcript, tags, name and speakers stay.
2. Restore the file from the recycle bin and open it in Spyglass. It plays again.
3. Choose **Clean up...**, **Audio with a transcript**, with one of the recordings a favourite. The number and size are right, and the favourite keeps its audio.
4. Run tidy and restart Spyglass. The transcripts that are left are still in the history.
5. Ask a connected assistant for the transcript of one of them.

## Start with Windows

1. Turn it on, sign out and in. Spyglass must be in the tray, without a window, and Print Screen must work.
2. Turn it off in Task Manager. The settings must say so.
3. Turn it off in the tray menu. The entry must be gone from Task Manager.

## Two monitors

Use different scaling, for example 100% and 150%. Repeat with the primary monitor on the right.

1. Both screens must freeze without a shift, border or blur.
2. Drag within each screen, and across both in both directions. The size label must match the file.
3. The magnifier follows the pointer. The bar moves along and fits, also on a portrait screen.
4. After a capture on the second screen, the panel appears there, above the taskbar.
5. Pin a capture and drag it to the other screen.
6. Press Ctrl + Print Screen on each screen, then try All screens.
7. Capture an area on screen 2, unplug it, and press Shift + Print Screen. The overlay must open.
8. Unplug a screen while the overlay is open. A message must appear.
9. Change the scaling while the panel and a pin are visible.

## Installer

1. Build the installer with `pwsh scripts/package.ps1`. Run `dist\release\Spyglass-Capture-Setup.exe` on a computer without developer tools. No question for an administrator appears.
2. Choose **Yes** for the start with Windows, sign out and in. Spyglass is in the tray and no window opens.
3. Run the installer again while Spyglass is in the tray and the editor is open. Spyglass quits, the editor asks to close, and your settings are the same afterwards.
4. Do the same during an audio recording. The recording is saved.
5. Uninstall while Spyglass runs. It quits, the Start menu links and the start with Windows are gone, and captures, settings and history are still there.
