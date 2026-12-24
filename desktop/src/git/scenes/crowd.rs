//! A project with many files that nobody reads.
use super::{dir, git, write};
use std::{fs, path::PathBuf};

/// A project after somebody has put documents into it, and packages that no .gitignore
/// leaves out.
pub(super) fn project() -> PathBuf {
    let at = dir("kargo-arsiv");
    fs::create_dir_all(&at).unwrap();
    git(&at, 0, &["init", "-q", "-b", "main"]);
    write(&at, "README.md", "# Kargo arşivi\n\nFaturaları okur.\n");
    let read = "import re\n\n\ndef tutar(metin):\n    bulunan = re.search(r\"Toplam (\\d+)\", metin)\n    return int(bulunan.group(1))\n\n\ndef tarih(metin):\n    return metin.split(\"\\n\")[0]\n";
    write(&at, "src/fatura.py", read);
    git(&at, 90, &["add", "-A"]);
    git(&at, 90, &["commit", "-q", "-m", "Faturaları oku"]);
    write(
        &at,
        "src/fatura.py",
        read.replace(
            "    return int(bulunan.group(1))",
            "    if bulunan is None:\n        raise ValueError(\"Tutar bulunamadı\")\n    return int(bulunan.group(1))",
        ),
    );
    write(
        &at,
        "README.md",
        "# Kargo arşivi\n\nFaturaları okur ve toplar.\n",
    );
    write(
        &at,
        "src/toplam.py",
        "from fatura import tutar\n\n\ndef toplam(metinler):\n    return sum(tutar(m) for m in metinler)\n",
    );
    for n in 1..=38 {
        let text = "0123456789abcdef\n".repeat((n % 7 + 1) * 9000);
        write(
            &at,
            &format!("evrak/fatura-{n:03}.pdf"),
            format!("%PDF-1.4\n{text}"),
        )
    }
    for n in 1..=6 {
        write(&at, &format!("evrak/tarama-{n}.png"), [0u8; 90_000])
    }
    for n in 0..640 {
        write(&at, &format!("node_modules/paket-{}/{n}.js", n % 40), "x\n")
    }
    at
}
