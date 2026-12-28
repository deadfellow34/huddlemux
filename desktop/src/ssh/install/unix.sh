# Puts the program that comes on stdin into the home folder of whoever is logged in.
# usage: sh -c '…' huddlemux-kur LENGTH VERSION
#
# install.rs makes one line of it for a login shell that can be bash, zsh, fish or csh.
# So every line ends as a whole command, and there is no single quote, no exclamation mark
# and no backslash but the one before a double quote. LENGTH and VERSION are the only words
# from outside, and both are our own. What is read here goes only into tests and back out.
umask 077;
size=$1; want="huddlemux $2"; new=;
tidy() { if [ -n "$new" ]; then rm -f "$new"; fi; new=; };
trap tidy EXIT;
trap "exit 1" HUP INT TERM PIPE;
no() { tidy; echo "{\"v\":1,\"wrong\":\"$1\"}"; exit 1; };
version() { "$1" --version </dev/null 2>/dev/null | head -n 1 | cut -c 1-60 | tr -cd "A-Za-z0-9 .+-"; };
# Every Huddlemux or older Ortak says this of itself. What does not is another program, or a broken one.
# No function here may be called huddlemux, or command -v would find that.
sane() { case $1 in "huddlemux "[0-9]*.[0-9]*.[0-9]*|"ortak "[0-9]*.[0-9]*.[0-9]*) return 0;; esac; return 1; };

# A program of this user below the home folder, with no link and no foreign folder on the way.
own() {
[ -f "$1" ] || return 1;
case $1 in */../*) return 1;; esac;
at=$1;
until [ "$at" = "$HOME" ]; do
if [ -L "$at" ]; then return 1; fi;
[ -O "$at" ] || return 1;
case $at in "$HOME"/*) at=${at%/*};; *) return 1;; esac;
done;
return 0;
};
look() { found=$(command -v huddlemux); case $found in /*) ;; *) found=;; esac; };

case $HOME in /*) ;; *) no home;; esac;
if [ -L "$HOME" ]; then no home; fi;
[ -d "$HOME" ] && [ -O "$HOME" ] || no home;
look;
to=$HOME/.local/bin/huddlemux;
if [ -n "$found" ] && own "$found"; then to=$found; else
for part in "$HOME/.local" "$HOME/.local/bin" "$to"; do
if [ -L "$part" ]; then no link; fi;
if [ -e "$part" ]; then [ -O "$part" ] || no owner; fi;
done;
if [ -e "$to" ]; then [ -f "$to" ] || no owner; fi;
mkdir -p "$HOME/.local/bin" || no write;
fi;
# The one that is replaced, and the one that a connection finds: neither may be a newer one,
# which install.rs decides before it sends a byte.
old=;
if [ -e "$to" ]; then old=$(version "$to"); sane "$old" || no other; fi;
also=;
if [ -n "$found" ]; then also=$(version "$found"); fi;

# Beside the old one, so that the last step is a rename. mktemp follows no link.
new=$(mktemp "${to%/*}/.huddlemux-XXXXXXXX") || { new=; no write; };
echo "{\"v\":1,\"ready\":\"$old\",\"found\":\"$also\"}";
head -c "$size" > "$new" || no write;
[ "$(wc -c < "$new" | tr -d " ")" = "$size" ] || no short;
chmod 755 "$new" || no write;
[ "$(version "$new")" = "$want" ] || no runs;
if [ -L "$to" ]; then no link; fi;
if [ -d "$to" ]; then no owner; fi;
mv -f "$new" "$to" || no write;
new=;
# Keep hmux current. Refresh the legacy command only when an older install left it here.
for alias in hmux ortak; do
p="${to%/*}/$alias";
if [ -L "$p" ]; then continue; fi;
if [ -e "$p" ]; then
if [ -f "$p" ] && [ -O "$p" ] && sane "$(version "$p")"; then ln -f "$to" "$p" 2>/dev/null || :; fi;
elif [ "$alias" = hmux ]; then ln "$to" "$p" 2>/dev/null || :;
fi;
done;

# Another one may still come first in the PATH, and that is the one a connection finds.
look;
first=;
if [ -n "$found" ]; then
if [ "$found" = "$to" ] || cmp -s "$found" "$to"; then :; else first=$(printf %s "$found" | tr -c "A-Za-z0-9/._ -" "?" | cut -c 1-200); fi;
fi;
echo "{\"v\":1,\"done\":true,\"first\":\"$first\"}";
