#!/bin/zsh -f
# Run only from the extracted macOS archive, beside the trusted CLI.
set -eu
umask 077
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
fail() { print -ru2 -- "$1"; exit 1; }
[[ -t 0 && -t 1 && -t 2 ]] || fail "Etkileşimli Terminal gerekli."
cli="${0:A:h}/huddlemux"
[[ -f "$cli" && -x "$cli" && ! -L "$cli" ]] || fail "Arşivi tamamen aç. Huddlemux CLI aynı klasörde olmalı."
[[ "$HOME" == /* && -O "$HOME" && ! -L "$HOME" ]] || fail "Kullanıcı klasörü doğrulanamadı."
if (( $# == 0 )); then
    project=$(/usr/bin/osascript -e 'POSIX path of (choose folder with prompt "SSH ile erişilecek Huddlemux projesini seç")') || exit 0
else
    project=$1
fi
[[ "$project" == /* && -d "$project" ]] || fail "Projenin tam yolunu seç."
cd -P -- "$project"
target="$HOME/.local/bin/huddlemux"
for location in "$HOME/.local" "$HOME/.local/bin" "$target"; do
    [[ ! -L "$location" && ( ! -e "$location" || -O "$location" ) ]] || fail "Bağlantı veya farklı sahip nedeniyle kurulum durdu."
done
if [[ -e "$target" ]]; then
    [[ -f "$target" && -x "$target" ]] || fail "Mevcut hedef bir CLI olarak doğrulanamadı."
    if ! /usr/bin/cmp -s "$cli" "$target"; then
        print -r -- "Kullanıcı kurulumunda farklı bir dosya var. Bu paketin sürümünü doğrula."
        print -r -- "Eski ~/.local/bin/huddlemux yedeklensin ve bu paketin CLI dosyası kurulsun mu?"
        read -r "answer?Güncellemek için G yaz. Enter ile vazgeç. "
        [[ "$answer" == G ]] || exit 0
        backup=$(/usr/bin/mktemp -d "$HOME/.local/bin/huddlemux-yedek.XXXXXXXX")
        /bin/ln "$target" "$backup/huddlemux"
        print -r -- "Önceki CLI yedeklendi · $backup/huddlemux"
        /bin/cp -p "$cli" "$backup/yeni"
        /usr/bin/cmp -s "$cli" "$backup/yeni" || fail "Kopya doğrulanamadı."
        [[ "$target" -ef "$backup/huddlemux" && ! -L "$target" ]] || fail "Kurulum sırasında hedef değişti."
        /bin/mv -f "$backup/yeni" "$target"
        # Only refresh aliases linked to the exact executable we replaced.
        for name in hmux ortak; do
            alias_file="$HOME/.local/bin/$name"
            [[ ! -L "$alias_file" && "$alias_file" -ef "$backup/huddlemux" ]] || continue
            /bin/ln "$target" "$backup/yeni"
            [[ ! -L "$alias_file" && "$alias_file" -ef "$backup/huddlemux" ]] || fail "Güncelleme sırasında komut değişti."
            /bin/mv -f "$backup/yeni" "$alias_file"
        done
        if [[ ! -e "$HOME/.local/bin/hmux" && ! -L "$HOME/.local/bin/hmux" ]]; then
            /bin/ln "$target" "$HOME/.local/bin/hmux"
        fi
    fi
fi
exec "$cli" ssh
