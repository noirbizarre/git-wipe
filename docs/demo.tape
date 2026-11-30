Output docs/images/demo.gif

Require git
Require git-wipe
Require ffmpeg
Set Shell bash
Set Width 1200
Set Height 700
Set FontSize 18
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms
Set Framerate 15
Env PS1 "demo ❯ "
Env HISTFILE "/dev/null"

# Fixture creation and cleanup belong to the parent so failed recordings clean up too.
Hide
Type `cd "$DEMO_REPO"; clear`
Enter
Wait /demo ❯/
Show

Type "git wipe status"
Enter
Wait /demo ❯/
Sleep 3s

Type "clear"
Enter
Type "git wipe"
Enter
Wait+Screen /Select branches to delete/
Sleep 3s
Enter
Wait+Screen /origin\/feature\/search/
Wait+Screen /Select branches to delete/
Sleep 3s
Enter
Wait /demo ❯/
Sleep 3s

Type "git wipe status"
Enter
Wait /demo ❯/
Sleep 4s
