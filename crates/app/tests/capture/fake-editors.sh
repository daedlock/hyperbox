#!/bin/sh
# Fake editors and a fake terminal for TextEditorApp.qml's captures, in the folder $1:
#   kitty   runs its arguments, as a terminal runs the command it is given;
#   nvim    its first argument says what it does (wait, save, done, fail); the file is its last;
#   code    ends at once, as an editor that gives the file to a running window does.
set -eu
dir=$1
mkdir -p "$dir"
printf '#!/bin/sh\nexec "$@"\n' > "$dir/kitty"
cat > "$dir/nvim" <<'NVIM'
#!/bin/sh
mode=$1
for file; do :; done
line='Could you send the old site’s logins before then?'
case "$mode" in
  wait) sleep 600 ;;
  save) sleep 0.3; printf '\n%s\n' "$line" >> "$file"; sleep 600 ;;
  done) sleep 0.3; printf '\n%s\n\nSam\n' "$line" >> "$file" ;;
  fail) sleep 0.3; printf 'half' > "$file"; exit 1 ;;
  *) sleep 0.2 ;;
esac
NVIM
printf '#!/bin/sh\nexit 0\n' > "$dir/code"
chmod +x "$dir/kitty" "$dir/nvim" "$dir/code"
