//! The language of a file, told by its name, for the painter of code.
use crate::paint;

/// Files that are known by their whole name.
const NAMES: &[(&str, &str)] = &[
    (
        "sh",
        "dockerfile containerfile makefile gnumakefile justfile procfile pkgbuild cmakelists.txt .bashrc .bash_profile .bash_aliases .profile .zshrc .zshenv .zprofile .envrc",
    ),
    (
        "rb",
        "gemfile rakefile podfile vagrantfile brewfile fastfile appfile guardfile",
    ),
    ("groovy", "jenkinsfile"),
    ("go", "go.mod go.work"),
    ("toml", "cargo.lock poetry.lock uv.lock pdm.lock pipfile"),
    (
        "json",
        "composer.lock flake.lock deno.lock pipfile.lock .babelrc .eslintrc .prettierrc .stylelintrc .swcrc",
    ),
    (
        "conf",
        ".env .gitignore .gitattributes .gitmodules .gitconfig .dockerignore .npmignore .eslintignore .prettierignore .editorconfig .npmrc .yarnrc yarn.lock codeowners requirements.txt",
    ),
];
/// Endings the painter has no name for, with one that it knows.
const ENDINGS: &[(&str, &str)] = &[
    ("py", "pyi pyw bzl star"),
    ("ts", "cts astro"),
    ("kt", "kts gradle sbt sc"),
    (
        "c",
        "hh hxx inl ipp tpp ino m mm metal glsl vert frag hlsl wgsl cu proto",
    ),
    ("cs", "csx"),
    ("php", "phtml"),
    ("rb", "rake gemspec podspec ru"),
    ("sql", "psql pgsql ddl"),
    ("css", "pcss postcss"),
    (
        "json",
        "jsonl ndjson geojson webmanifest ipynb har code-workspace tf tfvars hcl",
    ),
    ("conf", "cfg cnf desktop service socket timer"),
    ("sh", "ksh mk cmake command bats"),
    ("ps1", "psm1 psd1"),
    (
        "html",
        "htm xsd xsl xslt xaml csproj fsproj vbproj props targets storyboard xib rss atom resx",
    ),
];
/// What stands after the real ending of a copy or of a model.
const COPIES: &str = "bak orig old sample example dist template tmpl tpl in";

fn holds(words: &str, word: &str) -> bool {
    words.split(' ').any(|w| w == word)
}
fn listed(table: &[(&'static str, &str)], word: &str) -> Option<&'static str> {
    let row = table.iter().find(|(_, words)| holds(words, word))?;
    Some(row.0)
}
/// None for a file whose text stays in one colour.
pub fn language(path: &str) -> Option<&'static str> {
    let name = path.rsplit(['/', '\\']).next()?.to_lowercase();
    let mut name = name.as_str();
    while let Some((real, end)) = name.rsplit_once('.')
        && !real.is_empty()
        && holds(COPIES, end)
    {
        name = real
    }
    // "Dockerfile.dev" and ".env.local" say more after the name.
    let start = name.get(1..).and_then(|rest| rest.find('.'));
    let start = start.map_or(name, |i| &name[..i + 1]);
    let known = listed(NAMES, name)
        .or_else(|| listed(NAMES, start).filter(|_| matches!(start, "dockerfile" | ".env")));
    if let Some(known) = known {
        return paint::known(known);
    }
    let (_, end) = name.rsplit_once('.')?;
    paint::known(listed(ENDINGS, end).unwrap_or(end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_tells_the_language() {
        let all = [
            ("src/diff.rs", "rust"),
            ("SRC\\ANA.RS", "rust"),
            ("web/tip.d.ts", "javascript"),
            ("a/b.tsx", "javascript"),
            ("depo.pyi", "python"),
            ("build.gradle.kts", "java"),
            ("alt/Dockerfile", "bash"),
            ("Dockerfile.dev", "bash"),
            ("web.dockerfile", "bash"),
            ("Makefile", "bash"),
            (".zshrc", "bash"),
            ("Cargo.lock", "yaml"),
            (".env.local", "yaml"),
            ("config.yml.example", "yaml"),
            ("ayar.toml.bak", "yaml"),
            ("ağ.tf", "json"),
            ("Gemfile", "ruby"),
            ("sayfa.htm", "html"),
            ("oku.h.in", "c"),
        ];
        for (path, language) in all {
            assert_eq!(super::language(path), Some(language), "{path}");
        }
    }

    #[test]
    fn what_is_not_known_stays_plain() {
        for path in [
            "",
            "README.md",
            "notlar.txt",
            "LICENSE",
            "go",
            "bin/c",
            "x.",
            ".",
            "..",
            "şğü.çöp",
            "MANIFEST.in",
            "resim.png",
        ] {
            assert_eq!(super::language(path), None, "{path}");
        }
    }

    #[test]
    fn every_name_in_the_tables_is_known_to_the_painter() {
        for (language, _) in NAMES.iter().chain(ENDINGS) {
            assert!(paint::known(language).is_some(), "{language}");
        }
    }
}
