use super::super::scene::Item;
use super::*;

fn said(scene: &Scene) -> Vec<&str> {
    let words = scene.items.iter().filter_map(|item| match item {
        Item::Words { text, .. } => Some(text.as_str()),
        Item::Shape { .. } => None,
    });
    words.collect()
}
/// It is drawn, everything lies on the page, and these words are in it.
fn drawn(source: &str, words: &[&str]) -> Scene {
    let scene = scene(source).unwrap_or_else(|why| panic!("{why:?}: {source}"));
    let all = said(&scene);
    for word in words {
        assert!(
            all.iter().any(|own| own.contains(word)),
            "{word} is not in {all:?}"
        );
    }
    let (w, h) = (scene.size.width + 1., scene.size.height + 1.);
    for item in &scene.items {
        if let Item::Words { at, text, .. } = item {
            assert!(
                at.x > -1. && at.y > -1. && at.x < w && at.y < h,
                "{text} at {at:?} of {w} {h}"
            );
        }
    }
    scene
}
pub const FLOW: &str = "\
flowchart TD
    A([Kullanıcı isteği]) --> B{Oturum var mı?}
    B -- Evet --> C[İstek doğrulanır]
    B -->|Hayır| D[Giriş sayfası]
    D -.-> A
    subgraph sunucu [Sunucu]
        direction LR
        C --> E[(Veritabanı)]
        C ==> F[[Kuyruk]]
    end
    E & F --> G((Yanıt))
    classDef hata fill:#f99,stroke:#c00
    class D hata";
pub const SEQUENCE: &str = "\
sequenceDiagram
    autonumber
    actor K as Kullanıcı
    participant P as Pencere
    participant S as Sunucu
    K->>P: Dosyayı bırakır
    activate P
    P->>+S: Yükleme isteği
    alt boyut uygun
        S-->>P: Adres
        P->>S: Parçalar
        S->>S: Özeti denetler
    else çok büyük
        S--xP: Reddeder
    end
    S-->>-P: Tamam
    deactivate P
    Note over K,P: Dosya artık listede
    P-->>K: Bağlantı";

#[test]
fn a_flowchart_is_drawn_with_all_its_words() {
    drawn(
        FLOW,
        &[
            "Kullanıcı isteği",
            "Oturum var mı?",
            "Evet",
            "Hayır",
            "Veritabanı",
            "Sunucu",
        ],
    );
    drawn("graph LR; A-->B; B-->C", &["A", "B", "C"]);
    drawn(
        "---\ntitle: Akış\n---\n%%{init: {'theme':'dark'}}%%\nflowchart\n%% söz\nA-->B",
        &["Akış"],
    );
    drawn(
        "graph TD\nsubgraph bir\na-->b\nend\nsubgraph iki\nc\nend\nbir-->iki",
        &["bir", "iki"],
    );
    drawn("graph TD\nclick A href \"http://x\"\nA-->B", &["A"]);
}
#[test]
fn a_sequence_is_drawn_with_all_its_words() {
    drawn(
        SEQUENCE,
        &[
            "Kullanıcı",
            "Yükleme isteği",
            "alt",
            "çok büyük",
            "Dosya artık",
            "7",
        ],
    );
    drawn(
        "sequenceDiagram\nA->>A: kendi kendine\nloop her gün\nend",
        &["kendi", "her gün"],
    );
}
#[test]
fn states_are_drawn_with_all_their_words() {
    let scene = drawn(
        "stateDiagram-v2\n[*] --> Bekliyor\nBekliyor --> Calisiyor : başlat\nCalisiyor : İş sürüyor\n\
         state Calisiyor {\n[*] --> Okur\nOkur --> Yazar\nYazar --> [*]\n}\n\
         state secim <<choice>>\nCalisiyor --> secim\nsecim --> Bitti : tamam\n\
         secim --> Bekliyor : yeniden\nBitti --> [*]\nnote right of Bitti : Son durum",
        &["Bekliyor", "başlat", "Okur", "Son durum", "Calisiyor"],
    );
    assert!(scene.size.height > scene.size.width / 3.);
    drawn(
        "stateDiagram\nstate \"Uzun ad\" as s1\ns1 --> s2\nnote left of s2\niki\nsatır\nend note",
        &["Uzun ad", "iki"],
    );
}
#[test]
fn classes_and_tables_are_drawn_with_all_their_words() {
    drawn(
        "classDiagram\nclass Hayvan {\n<<abstract>>\n+String ad\n+ses() void\n}\nHayvan <|-- Kedi\n\
         Kedi : +tirman(List~Agac~ agaclar)\nHayvan \"1\" --> \"0..*\" Sahip : sahibi\n\
         note for Kedi \"Uyur\"\nnamespace Evde {\nclass Sahip\n}",
        &[
            "«abstract»",
            "+String ad",
            "List<Agac>",
            "0..*",
            "sahibi",
            "Uyur",
            "Evde",
        ],
    );
    drawn(
        "erDiagram\nMUSTERI ||--o{ SIPARIS : verir\nSIPARIS ||--|{ SATIR : içerir\n\
         MUSTERI {\nint id PK\nstring ad \"Tam ad\"\nstring eposta UK\n}\np[Kişi] }o..o| MUSTERI : olabilir",
        &["MUSTERI", "verir", "eposta", "UK", "Tam ad", "Kişi"],
    );
}
#[test]
fn charts_are_drawn_with_all_their_words() {
    drawn(
        "pie showData title Diller\n\"Rust\" : 60\n\"Diğer\" : 40",
        &["Diller", "Rust", "60%"],
    );
    drawn(
        "gantt\ntitle Plan\ndateFormat YYYY-MM-DD\nsection Hazırlık\nÇizim :done, a, 2026-01-05, 5d\n\
         Yazım :active, b, after a, 10d\nsection Yayın\nSürüm :milestone, after b, 0d",
        &["Plan", "Hazırlık", "✓ Çizim", "Yazım", "Sürüm"],
    );
}
#[test]
fn other_kinds_and_broken_ones_stay_code() {
    for (source, why) in [
        ("", Why::Broken),
        ("%% yalnız söz", Why::Broken),
        ("mindmap\n  root", Why::Unknown),
        ("gitGraph\ncommit", Why::Unknown),
        ("merhaba dünya", Why::Unknown),
        ("graph TD", Why::Broken),
        ("graph XY\nA-->B", Why::Broken),
        ("graph TD\nA[açık --> B", Why::Broken),
        ("graph TD\nA -->", Why::Broken),
        ("graph TD\nsubgraph a\nb", Why::Broken),
        ("graph TD\nend", Why::Broken),
        ("sequenceDiagram", Why::Broken),
        ("sequenceDiagram\nA B", Why::Broken),
        ("stateDiagram\nstate a {", Why::Broken),
        ("classDiagram\nclass A {\n+b", Why::Broken),
        ("erDiagram\nA ||--o{", Why::Broken),
        ("erDiagram\nA {\nx\n}", Why::Broken),
        ("pie\nx", Why::Broken),
        ("gantt\nx", Why::Broken),
    ] {
        assert_eq!(scene(source).err(), Some(why), "{source}");
    }
}
#[test]
fn hostile_ones_end_quickly() {
    // This test also measures text when it runs without a window.
    #[cfg(windows)]
    crate::testing::prepare_fonts();
    let begin = std::time::Instant::now();
    let rows =
        |row: &dyn Fn(usize) -> String, count: usize| (0..count).map(row).collect::<String>();
    let many = |head: &str, row: &dyn Fn(usize) -> String| format!("{head}\n{}", rows(row, 1400));
    for source in [
        many("graph TD", &|n| format!("a{n}-->a{}\n", n * 7 % 1400)),
        many("graph TD", &|_| "subgraph x\n".into()),
        format!("graph TD\n{}", "a & ".repeat(900)),
        format!(
            "graph TD\n{} --> {}",
            "a & ".repeat(300) + "a",
            "b & ".repeat(300) + "b"
        ),
        format!("graph TD\nA{}", "[".repeat(3000)),
        many("sequenceDiagram", &|n| format!("a{n}->>b: x\n")),
        many("sequenceDiagram", &|_| "a->>+b: x\n".into()),
        many("sequenceDiagram", &|_| "loop x\n".into()),
        format!("sequenceDiagram\n{}", "a-".repeat(1900)),
        many("stateDiagram", &|n| format!("state s{n} {{\n")),
        many("classDiagram", &|_| "A : +b\n".into()),
        format!("classDiagram\nclass A{}", "~".repeat(3900)),
        format!("erDiagram\n\"{}", "||--".repeat(900)),
        many("gantt", &|n| format!("a :a{n}, after a{}, 1d\n", n + 1)),
        many("pie", &|_| "\"a\" : 1\n".into()),
        "x".repeat(1 << 20),
        "%%{".repeat(10_000),
        "---".repeat(9000),
    ] {
        let head: String = source.chars().take(60).collect();
        assert!(scene(&source).is_err(), "{head}");
    }
    // These are only words, and are cut.
    for words in ["<b ", "&#", "söz ", "\u{202e}"] {
        assert!(
            scene(&format!("graph TD\nA[{}]", words.repeat(600))).is_ok(),
            "{words}"
        );
    }
    assert!(begin.elapsed().as_secs() < 10, "{:?}", begin.elapsed());
}
/// Whatever stands there, the answer is a drawing or a reason.
#[test]
fn pieces_in_any_order_never_break_it() {
    let heads = [
        "graph LR",
        "sequenceDiagram",
        "stateDiagram-v2",
        "classDiagram",
        "erDiagram",
        "pie",
        "gantt",
    ];
    let pieces = [
        "A",
        "B",
        "ç",
        " ",
        " ",
        "\n",
        "\n",
        "-->",
        "--",
        "-.",
        ".->",
        "==>",
        "|",
        "\"",
        "[",
        "]",
        "(",
        ")",
        "{",
        "}",
        ":",
        ";",
        "&",
        "end",
        "\nend\n",
        "\nsubgraph ",
        "\nstate ",
        "\nclass ",
        "\nnote ",
        "\nNote over A: x\n",
        "\nloop x\n",
        "->>",
        "-->>",
        "+",
        "-",
        "<|--",
        "*",
        "o{",
        "||--o{",
        "[*]",
        "<<",
        ">>",
        "~",
        "@{",
        ":::",
        "2026-01-01",
        "3d",
        ",",
        "after ",
        "%%",
        "#",
        "<br>",
        "42",
        "\ndirection LR\n",
        "\nautonumber\n",
        "\nA-->B\n",
        "\nA->>B: x\n",
        "\nelse\n",
        "\nactivate A\n",
        "\nsection x\n",
        "é́",
        "🙂",
    ];
    let mut seed = 11u64;
    let mut next = |most: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % most
    };
    let mut good = 0;
    for round in 0..14_000 {
        let mut source = format!("{}\n", heads[round % heads.len()]);
        for _ in 0..next(16) {
            source.push_str(pieces[next(pieces.len())])
        }
        if let Ok(scene) = scene(&source) {
            assert!(scene.sound(), "{source}");
            good += 1
        }
    }
    assert!(good > 100, "{good}");
}
