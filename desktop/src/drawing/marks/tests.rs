use super::*;

fn same(text: &str) {
    assert_eq!(written(text), text);
}
/// The formulas in sentences.
fn small(text: &str) -> Vec<String> {
    let new = written(text);
    let parts = new.split('`').filter_map(bare);
    parts.map(str::to_owned).collect()
}
#[test]
fn money_and_names_of_a_shell_are_no_formulas() {
    for text in [
        "$5 and $10",
        "Aylık $5, yıllık $50.",
        "Fiyat $20/ay ya da $200/yıl",
        "from $5-$10 per seat",
        "$5/$10",
        "**$5**/ay ve **$10**/ay",
        "$3.50 per 1M input / $15 per 1M output",
        "$1M–$2M",
        "$1M ve 2M$",
        "$HOME ve $PATH",
        "$HOME:$PATH",
        "$HOME$",
        "echo $$ and $$",
        "PID $$, sonra $!",
        "${a}-${b}",
        "$(date) $(whoami)",
        "$('x').on($('y'))",
        "$1$2 ile $3$4",
        "`$x$` ve `$$y$$`",
        "```\n$x^2$\n```",
        "```sh\necho $$x = 1$$\n```",
        "    $x^2$",
        "\\$5 ve \\$x$",
        "[a](https://x.y/$a^2$)",
        "<https://x.y/$a^2$>",
        "<a href=\"$x^2$\">",
        "Kaynak \\[1\\] ve \\[link\\]",
        "- \\[x\\] bitti",
        "\\[x\\]",
        "\\(foo bar\\) yaz",
        "US$5=A$7",
        "$10 = 300 TL ve 5$",
        "$10/ay,20$",
        "$total = $price * $qty",
        "$a=$b",
        "$PATH_A=$",
        "^a$|^b$",
        "^(a|b)$|^(c|d)$",
        r"^\d{3}$|^\d{4}$",
        "$ (10-20 TL) $$ (20-50 TL) $$$ (50-100 TL)",
        r"dp\[i+1\] değeri",
        r"f\(x+1\) çağrısı",
        r"Kaynak \[^1\]",
        "$$\nx = 1\n~~~~~~~~~~\ny = 2\n$$",
        "| $5 | $10 |\n| --- | --- |\n| $5 | $6 |",
        "| a |\n|---|\n|$5|$10|",
        "$ x^2 $ değil",
        "$x$y",
        "$$\nBEGIN\n  RETURN total;\nEND;\n$$",
        "$$",
        "$",
        "\\",
        "\\(",
        "\\[",
        "a $",
        "$ğ$",
        "$x^2\ny$",
        "$$x\n\ny$$",
    ] {
        same(text)
    }
}
#[test]
fn formulas_in_a_sentence_are_found() {
    for (text, found) in [
        ("$x$ ile $y$", vec!["x", "y"]),
        ("Alan $a^2$, çevre $4a$.", vec!["a^2", "4a"]),
        (r"Karmaşıklık \(O(n \log n)\) olur.", vec![r"O(n \log n)"]),
        ("$5$ ile $10$ arası", vec!["5", "10"]),
        (
            r"**$\alpha_i$** ve ($x \in [0, 1)$)",
            vec![r"\alpha_i", r"x \in [0, 1)"],
        ),
        ("- $d_{model}$ boyutu", vec!["d_{model}"]),
        (r"$P_{\text{max}} = 5$", vec![r"P_{\text{max}} = 5"]),
        ("$a, b$ sayıları", vec!["a, b"]),
        ("$|x|$ ve $f(x)$", vec!["|x|", "f(x)"]),
        (r"设\(x^2\)为", vec!["x^2"]),
        ("## Başlık $x^2$", vec!["x^2"]),
        (r"\(n\) tane", vec!["n"]),
        ("$5 ödedim, $x^2$ hesapladım", vec!["x^2"]),
        ("[$x^2$](https://a.b)", vec!["x^2"]),
        (
            "| $x^2$ | 3 |\n| --- | --- |\n| $y_1$ | $5 |",
            vec!["x^2", "y_1"],
        ),
    ] {
        assert_eq!(small(text), found, "{text}");
    }
    // The text around it stays.
    let new = written("Alan $a^2$, çevre");
    assert_eq!(new, format!("Alan `{SIGN}$a^2$`, çevre"));
}
#[test]
fn a_formula_of_its_own_becomes_a_block() {
    for (text, new) in [
        ("$$x = 1$$", "~~~~~~~~math\nx = 1\n~~~~~~~~"),
        ("$$\nx\n= 1\n$$\nSon", "~~~~~~~~math\nx\n= 1\n~~~~~~~~\nSon"),
        ("\\[ E = mc^2 \\].", "~~~~~~~~math\nE = mc^2.\n~~~~~~~~"),
        (
            "- madde\n  $$\n  x=1\n  $$",
            "- madde\n  ~~~~~~~~math\n  x=1\n  ~~~~~~~~",
        ),
        ("- $$x=1$$", "- ~~~~~~~~math\n  x=1\n  ~~~~~~~~"),
        ("> \\[\n> x=1\n> \\]", "> ~~~~~~~~math\n> x=1\n> ~~~~~~~~"),
        (
            "Sonuç $$x = y$$ olur.",
            "Sonuç \n~~~~~~~~math\nx = y\n~~~~~~~~\nolur.",
        ),
        ("$$x$$", "~~~~~~~~math\nx\n~~~~~~~~"),
        ("$$\na\n> b\n$$", "~~~~~~~~math\na\n> b\n~~~~~~~~"),
    ] {
        assert_eq!(written(text), new, "{text}");
    }
}
#[test]
fn a_block_that_is_still_written_is_code_already() {
    assert_eq!(
        written("Bak:\n\n$$\n\\frac{a}{b"),
        "Bak:\n\n~~~~~~~~math open\n\\frac{a}{b"
    );
    assert_eq!(written("\\[\na_1 = b_1"), "~~~~~~~~math open\na_1 = b_1");
    for text in [
        "$$\n",
        "$$\nx = 1\n\nBaşka",
        "$$ x",
        "$$\nSELECT ad\nFROM b",
    ] {
        same(text)
    }
}
#[test]
fn hostile_text_takes_no_time() {
    for text in [
        "$".repeat(100_000),
        "$x ".repeat(50_000),
        "\\(".repeat(50_000),
        "\\[\n".repeat(30_000),
        "$$\n".repeat(30_000),
        "$a^2$ ".repeat(20_000),
        "$`".repeat(40_000),
    ] {
        let start = std::time::Instant::now();
        let _ = written(&text);
        assert!(start.elapsed().as_secs() < 5, "{}", &text[..6]);
    }
}
