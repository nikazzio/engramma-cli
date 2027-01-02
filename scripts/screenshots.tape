# Record Overview, a repository sync preview and an archive diff.
Output docs/assets/engramma-app.gif

Require bash
Require ttyd
Require ffmpeg

Set Shell bash
Set FontSize 16
Set Width 1560
Set Height 840
Set Padding 24
Set Theme "Catppuccin Mocha"
Set TypingSpeed 25ms

Hide
Type "unset CI NO_COLOR ENGRAMMA_ICONS; export TERM=xterm-256color COLORTERM=truecolor; bash scripts/sample-app.sh"
Enter
Wait+Screen@60s /Review address/
Show
Sleep 2s
Screenshot docs/assets/engramma-app.png
Sleep 600ms
Type "/worker"
Enter
Sleep 1200ms
Tab
Right
Wait+Screen@10s /Enter Run/
Sleep 1500ms
Escape
Sleep 500ms
Escape
Escape
Down
Down@230ms 5
Enter
Down
Wait+Screen@15s /Project code .* Incoming/
Sleep 1s
Right
Wait+Screen@15s /Space Open diff/
Down
Sleep 1800ms
Left
Down
Sleep 1800ms

# Select storefront and wait for its local changes.
Down
Sleep 800ms
Enter
Sleep 800ms
Down@350ms 2
Wait+Screen@15s /Unsaved archive files/
Sleep 1500ms

# Read the effects of a sync, then leave without applying it.
Type "s"
Wait+Screen@30s /Apply sync to studio\/storefront/
Wait+Screen@15s /No archive pull, commit or push/
Sleep 2s
Screenshot docs/assets/engramma-sync-preview.png
Sleep 1500ms
Escape
Wait+Screen@30s /Esc Quit/
Sleep 800ms

# Compare the archive files side by side.
Wait+Screen@15s /Unsaved archive files/
Right
Wait+Screen@15s /Space Open diff/
Down
Sleep 1200ms
Space
Wait+Screen@30s /Staging uses port 9090/
Sleep 4s
Escape
Wait+Screen@15s /Space Open diff/
Sleep 800ms
Escape
Wait+Screen@30s /Esc Quit/
Sleep 1500ms
