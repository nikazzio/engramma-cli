# shellcheck shell=bash
# shellcheck disable=SC2034 # the icons are used by lib/ui.sh

# The symbols of the outcomes, in three sets: nerd (Nerd Font glyphs, codes in
# the Font Awesome range of the font), unicode (ordinary symbols) and ascii.
# The "icons" setting (lib/config.sh) picks one. With auto: unicode in a
# terminal, ascii in a pipe or a log, where a private glyph would be a stray
# character. Every icon takes one column. ON and OFF mark what is present or
# missing in a list; UP and DOWN count commits to send and to receive. ARROW
# joins the two sides of a change inside a message (two columns in ascii).

load_icons() {
	local set
	set="${1:-$(config_value icons)}"
	if [[ "$set" == auto ]]; then
		if [[ -t 1 ]] && ! $PLAIN; then set=unicode; else set=ascii; fi
	fi
	ICON_SET="$set"
	case "$set" in
		nerd)
			ICON_OK=$'\xef\x80\x8c'   # U+F00C check
			ICON_DONE=$'\xef\x81\xa7' # U+F067 plus
			ICON_INFO=$'\xef\x81\x9a' # U+F05A info
			ICON_DRY=$'\xef\x81\xae'  # U+F06E eye
			ICON_WARN=$'\xef\x81\xb1' # U+F071 warning triangle
			ICON_ERR=$'\xef\x80\x8d'  # U+F00D cross
			ICON_SKIP=$'\xef\x81\xa8' # U+F068 minus
			ICON_FIX=$'\xef\x81\x94'  # U+F054 chevron
			ICON_ON="●" ICON_OFF="○" ICON_UP="↑" ICON_DOWN="↓"
			ICON_ARROW=$'\xef\x81\xa1' # U+F061 arrow right
			;;
		unicode)
			ICON_OK="✔" ICON_DONE="✚" ICON_INFO="•" ICON_DRY="◇"
			ICON_WARN="▲" ICON_ERR="✖" ICON_SKIP="–" ICON_FIX="↳"
			ICON_ON="●" ICON_OFF="○" ICON_UP="↑" ICON_DOWN="↓" ICON_ARROW="⟶"
			;;
		*)
			ICON_OK="o" ICON_DONE="+" ICON_INFO="i" ICON_DRY="~"
			ICON_WARN="!" ICON_ERR="x" ICON_SKIP="-" ICON_FIX=">"
			ICON_ON="*" ICON_OFF="." ICON_UP="^" ICON_DOWN="v" ICON_ARROW="->"
			;;
	esac
}
