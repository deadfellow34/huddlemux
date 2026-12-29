//! Pictures of drawings in an answer. Never compiled into the shipped app.
use super::{Act, Kind, store};
use crate::{
    app::{App, Doc, Msg},
    visual::showcase::Scene,
};
use iced::Task;

const FORMULAS: &str = "## Beklenen gecikme

Kargoların gelişi $\\lambda$ hızında bir Poisson süreci sayılır; yük oranı $\\rho = \\lambda / \\mu < 1$ kaldığı sürece kuyruk büyümez. Ortalama bekleme süresi şudur:

$$
W_q = \\frac{\\lambda \\, \\mathbb{E}[S^2]}{2\\,(1 - \\rho)}, \\qquad \\sigma = \\sqrt{\\frac{1}{n} \\sum_{i=1}^{n} (x_i - \\bar{x})^2}
$$

Ölçümlerde $n = 1200$ ve \\(\\bar{x} \\approx 42\\) dakika çıktı. Geçiş olasılıkları küçük bir tabloya sığar:

\\[
P = \\begin{pmatrix} 0.9 & 0.1 \\\\ 0.4 & 0.6 \\end{pmatrix}, \\quad
f(t) = \\begin{cases} \\lambda e^{-\\lambda t} & t \\ge 0 \\\\ 0 & t < 0 \\end{cases}
\\]

Sunucu ayda $5 ile $10 arasında tutar; yolu `$HOME/kargo` altında.
";
const FLOW: &str = "İstek şu yoldan geçiyor:

```mermaid
flowchart TD
    A([Kullanıcı isteği]) --> B{Oturum var mı?}
    B -->|Evet| C[İstek doğrulanır]
    B -->|Hayır| D[Giriş sayfası]
    D -.-> A
    subgraph sunucu [Sunucu]
        C --> E[(Veritabanı)]
        C --> F[[Kuyruk]]
    end
    E --> G((Yanıt))
    F --> G
```

Kuyruk yalnız uzun süren işler için.
";
const SEQUENCE: &str = "Yükleme sırasında konuşma şöyle:

```mermaid
sequenceDiagram
    autonumber
    actor K as Kullanıcı
    participant P as Pencere
    participant S as Sunucu
    K->>P: Dosyayı bırakır
    P->>+S: Yükleme isteği
    alt boyut uygun
        S-->>P: Adres
        P->>S: Parçalar
        S->>S: Özeti denetler
    else çok büyük
        S--xP: Reddeder
    end
    S-->>-P: Tamam
    Note over K,P: Dosya artık listede
```
";
const OTHERS: &str = "Bunlar da var:

```mermaid
mindmap
  Kargo
    Takip
    Ödeme
```

```mermaid
pie title Kodun dilleri
  \"Rust\" : 62.5
  \"TypeScript\" : 21
  \"Kabuk\" : 16.5
```
";

const WIDE: &str = "1. Kargo listesi sunucudan gelir, her satır için süre şudur:

   $$t_i = \\frac{d_i}{v} + \\varepsilon_i$$

2. İstekler şöyle dağılır:

   ```mermaid
   graph LR
     U[Tarayıcı] -->|HTTPS| N[Nginx]
     N --> A1[API 1]
     N --> A2[API 2]
     N --> A3[API 3]
     subgraph veri[Veri katmanı]
       P[(PostgreSQL)]
       R[(Redis)]
     end
     A1 & A2 & A3 --> P
     A3 -.->|önbellek| R
     P -->|yedek| S3[/Nesne deposu/]
   ```

> Alıntıda da: \\(a^2 + b^2 = c^2\\)
";

fn top(app: &mut App) -> Task<Msg> {
    let last = app.current().docs.len() - 1;
    app.tab().show(last)
}
fn said(app: &mut App, text: &str) -> Task<Msg> {
    app.toast = None;
    app.extra.card = None;
    app.tab().add_doc(Doc::new(false, text.into()));
    let last = app.current().docs.len() - 1;
    app.update(Msg::Latest).chain(app.tab().show(last))
}
const fn scene(name: &'static str, setup: fn(&mut App) -> Task<Msg>) -> Scene {
    Scene {
        name,
        setup,
        ready: |_| store::idle(),
    }
}
/// The key of the last diagram in the last answer.
fn last(app: &App) -> u64 {
    let doc = app.current().docs.last().unwrap();
    let mut code = "";
    for n in 0..8 {
        if let Some((_, own)) = doc.code(n) {
            code = own
        }
    }
    store::key(Kind::Diagram, code.trim_end())
}
pub(crate) const SCENES: &[Scene] = &[
    scene("show-drawing-formulas", |app| said(app, FORMULAS)),
    scene("show-drawing-flow", |app| said(app, FLOW)),
    // From its first line on, now that the drawing has its height.
    scene("show-drawing-flow-top", top),
    scene("show-drawing-sequence", |app| said(app, SEQUENCE)),
    scene("show-drawing-sequence-top", top),
    scene("show-drawing-large", |app| {
        let key = last(app);
        app.update(Act::Open(key).into())
    }),
    scene("show-drawing-others", |app| said(app, OTHERS)),
    scene("show-drawing-code", |app| {
        let key = last(app);
        app.update(Act::Switch(key, true).into())
    }),
    scene("show-drawing-wide", |app| said(app, WIDE)),
    scene("show-drawing-wide-top", top),
];
