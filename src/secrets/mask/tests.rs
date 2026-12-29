use super::*;

/// What goes in, and exactly what the next assistant gets to read.
const HIDDEN: &[(&str, &str)] = &[
    // The request around a key is what the next assistant needs.
    (
        "OPENAI_API_KEY=sk-proj-1234567890abcdefghijklmnop ile dene, sonra README'yi güncelle",
        "OPENAI_API_KEY=[REDACTED] ile dene, sonra README'yi güncelle",
    ),
    (
        "token=ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ123456",
        "token=[REDACTED]",
    ),
    (
        "Anahtar AKIAIOSFODNN7EXAMPLE idi.",
        "Anahtar [REDACTED] idi.",
    ),
    (
        "AWS secret: wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        "AWS secret: [REDACTED]",
    ),
    (
        "aws_secret_access_key = wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        "aws_secret_access_key = [REDACTED]",
    ),
    (
        "Bunu dene: aB3d/fG7hJ9+L1mN3pQ5rS7tU9vW1x/3zA5bC7dE9f",
        "Bunu dene: [REDACTED]",
    ),
    (
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N ile dene",
        "[REDACTED] ile dene",
    ),
    (
        "Gizli olan q8ZrT2vLx9KpW4nB7sYd idi, değiştirdim",
        "Gizli olan [REDACTED] idi, değiştirdim",
    ),
    (
        "Bunu kullan: aB3dE5fG7hJ9kL1mN3pQ5rS7",
        "Bunu kullan: [REDACTED]",
    ),
    (
        // Made up as well. In one piece it raises a false alarm on GitHub.
        concat!("tskey-auth-kAbC123CNTRL", "-9f8e7d6c5b4a ile bağla"),
        "[REDACTED] ile bağla",
    ),
    ("gsk_a1b2c3d4e5f6g7h8i9j0 ekle", "[REDACTED] ekle"),
    (
        r"yaz:\nghp_ABCDEFGHIJKLMNOPQRST123456\nson",
        r"yaz:\n[REDACTED]\nson",
    ),
    // Names and values, however they are written.
    ("password=private", "password=[REDACTED]"),
    ("parola: password=1", "parola: password=[REDACTED]"),
    ("export DB_PASS=abc", "export DB_PASS=[REDACTED]"),
    ("MY_SECRET=\"iki kelime\"", "MY_SECRET=\"[REDACTED]\""),
    (
        "$env:API_TOKEN = \"abc123def\"",
        "$env:API_TOKEN = \"[REDACTED]\"",
    ),
    (
        r#"{"user":"ada","password":"hunter2","port":5432}"#,
        r#"{"user":"ada","password":"[REDACTED]","port":5432}"#,
    ),
    (
        r#"{\"password\":\"hunter2\",\"port\":1}"#,
        r#"{\"password\":\"[REDACTED]\",\"port\":1}"#,
    ),
    (
        "{password:hunter2,user:ada}",
        "{password:[REDACTED],user:ada}",
    ),
    (":password => \"hunter2\"", ":password => \"[REDACTED]\""),
    (
        "if password == \"hunter2\" {",
        "if password == \"[REDACTED]\" {",
    ),
    (
        "config[\"apiKey\"] = 'abc-123-def'",
        "config[\"apiKey\"] = '[REDACTED]'",
    ),
    (
        "Server=db;User Id=sa;Password=abc;Encrypt=true",
        "Server=db;User Id=sa;Password=[REDACTED];Encrypt=true",
    ),
    (
        "user=ada&password=x1&tab=2",
        "user=ada&password=[REDACTED]&tab=2",
    ),
    ("session_id=81f0c2", "session_id=[REDACTED]"),
    (
        "deploy --password hunter2 --port 22",
        "deploy --password [REDACTED] --port 22",
    ),
    (
        "deploy --token=abcd --port 22",
        "deploy --token=[REDACTED] --port 22",
    ),
    (
        "sshpass -p hunter2 ssh ada@sunucu",
        "sshpass -p [REDACTED] ssh ada@sunucu",
    ),
    (
        "mysqldump -u root -phunter2 app",
        "mysqldump -u root -p[REDACTED] app",
    ),
    (
        "PGPASSWORD=abc psql -h db",
        "PGPASSWORD=[REDACTED] psql -h db",
    ),
    ("Password:hunter2", "Password:[REDACTED]"),
    (
        "user: ada\npassword: hunter2\nport: 22",
        "user: ada\npassword: [REDACTED]\nport: 22",
    ),
    (
        "CREATE USER ada WITH PASSWORD 'kelebek';",
        "CREATE USER ada WITH PASSWORD '[REDACTED]';",
    ),
    // Sentences, in both languages.
    ("Şifre: kelebek", "Şifre: [REDACTED]"),
    ("ŞİFRE: 1234", "ŞİFRE: [REDACTED]"),
    ("Şifre: 28.12.1990", "Şifre: [REDACTED]"),
    ("**Parola:** Ankara.1923!", "**Parola:** [REDACTED]"),
    (
        "- **Şifre** (yönetici): `kelebek`",
        "- **Şifre** (yönetici): `[REDACTED]`",
    ),
    (
        "Kullanıcı: ada, şifre: kelebek. Sonra derle ve testleri çalıştır.",
        "Kullanıcı: ada, şifre: [REDACTED]. Sonra derle ve testleri çalıştır.",
    ),
    ("Parola: mavi deniz soğuk rüzgar", "Parola: [REDACTED]"),
    (
        "şifrem Abc123 olsun, kaydet",
        "şifrem [REDACTED] olsun, kaydet",
    ),
    (
        "the password is hunter2, log in",
        "the password is [REDACTED], log in",
    ),
    ("My password is butterfly", "My password is [REDACTED]"),
    (
        "set the password to butterfly",
        "set the password to [REDACTED]",
    ),
    (
        "the API key is 9f8e7d6c5b4a, try it",
        "the API key is [REDACTED], try it",
    ),
    (
        "token 9f8e7d6c5b4a çalışmıyor",
        "token [REDACTED] çalışmıyor",
    ),
    (
        "P@ssw0rd99 bizim ortak şifre",
        "[REDACTED] bizim ortak şifre",
    ),
    ("şifre:\nhunter2\ndevam et", "şifre:\n[REDACTED]\ndevam et"),
    (
        "Kullanıcı ve şifre:\nada\nkelebek\n\nBununla gir.",
        "Kullanıcı ve şifre:\n[REDACTED]\n\nBununla gir.",
    ),
    (
        "Username\nada\nPassword\nhunter2\n",
        "Username\nada\nPassword\n[REDACTED]\n",
    ),
    ("şifreyi hunter2 yaptım", "şifreyi [REDACTED] yaptım"),
    ("API key'im: 9f8e7d6c5b4a", "API key'im: [REDACTED]"),
    ("tokenım 9f8e7d6c5b4a oldu", "tokenım [REDACTED] oldu"),
    (
        "panel şifresi için ada:hunter2 yaz",
        "panel şifresi için ada:[REDACTED] yaz",
    ),
    ("Ankara@2024 ortak şifremiz", "[REDACTED] ortak şifremiz"),
    (
        "Token:\n```\nab12cd34\n```\nbu",
        "Token:\n```\n[REDACTED]\n```\nbu",
    ),
    ("| şifre | hunter2 |", "| şifre | [REDACTED] |"),
    ("| key | kelebek42 |", "| key | [REDACTED] |"),
    (
        "API_TOKEN=\naHVudGVyMjM=\nson",
        "API_TOKEN=\n[REDACTED]\nson",
    ),
    // What a program takes behind a short option, or from another one.
    (
        "docker login -u ada -p kelebek kayit.ornek.com",
        "docker login -u ada -p [REDACTED] kayit.ornek.com",
    ),
    (
        "sudo /usr/bin/podman login -pkelebek",
        "sudo /usr/bin/podman login -p[REDACTED]",
    ),
    (
        "docker login -p='mavi deniz' -u ada",
        "docker login -p='[REDACTED]' -u ada",
    ),
    (
        "[\"docker\", \"login\", \"-p\", \"kelebek\"]",
        "[\"docker\", \"login\", \"-p\", \"[REDACTED]\"]",
    ),
    (
        "docker login \\\n  -u ada \\\n  -p kelebek\nls -p x",
        "docker login \\\n  -u ada \\\n  -p [REDACTED]\nls -p x",
    ),
    (
        "mongosh -u ada -p kelebek --port 27017",
        "mongosh -u ada -p [REDACTED] --port 27017",
    ),
    (
        "docker exec -it db mongo -u ada -p 4271",
        "docker exec -it db mongo -u ada -p [REDACTED]",
    ),
    (
        "redis-cli -h db -p 6379 -a kelebek ping",
        "redis-cli -h db -p 6379 -a [REDACTED] ping",
    ),
    (
        "sshpass -pkelebek ssh -p 22 ada@db",
        "sshpass -p[REDACTED] ssh -p 22 ada@db",
    ),
    (
        "sshpass -p 'mavi deniz' ssh ada@db",
        "sshpass -p '[REDACTED]' ssh ada@db",
    ),
    (
        "curl -uada:kelebek https://ornek.com",
        "curl -uada:[REDACTED] https://ornek.com",
    ),
    (
        "curl -sSu ada:kelebek -o a.json https://ornek.com",
        "curl -sSu ada:[REDACTED] -o a.json https://ornek.com",
    ),
    (
        "curl --user=ada:kelebek https://ornek.com",
        "curl --user=ada:[REDACTED] https://ornek.com",
    ),
    (
        "zip -P kelebek a.zip b.txt && unzip -oP kelebek a.zip",
        "zip -P [REDACTED] a.zip b.txt && unzip -oP [REDACTED] a.zip",
    ),
    ("zip -rPkelebek a.zip b", "zip -rP[REDACTED] a.zip b"),
    (
        "ldapsearch -xw kelebek -b dc=ornek",
        "ldapsearch -xw [REDACTED] -b dc=ornek",
    ),
    (
        "ssh-keygen -t ed25519 -N kelebek -f a",
        "ssh-keygen -t ed25519 -N [REDACTED] -f a",
    ),
    (
        "security unlock-keychain -p kelebek a.keychain",
        "security unlock-keychain -p [REDACTED] a.keychain",
    ),
    (
        "openssl rsa -in a.pem -passin pass:kelebek",
        "openssl rsa -in a.pem -passin pass:[REDACTED]",
    ),
    (
        "deploy --password \"mavi deniz\" --port 22",
        "deploy --password \"[REDACTED]\" --port 22",
    ),
    (
        "echo kelebek | sudo -S apt update",
        "echo [REDACTED] | sudo -S apt update",
    ),
    (
        "cd a; echo -n 'mavi;deniz'|sudo -u ada -kS ls",
        "cd a; echo -n '[REDACTED]'|sudo -u ada -kS ls",
    ),
    (
        "ssh db \"echo kelebek | sudo -S reboot\"",
        "ssh db \"echo [REDACTED] | sudo -S reboot\"",
    ),
    (
        "printf '%s\\n' \"kelebek\" | docker login -u ada --password-stdin",
        "printf '%s\\n' \"[REDACTED]\" | docker login -u ada --password-stdin",
    ),
    (
        "echo a2VsZWJlaw== | base64 -d | docker login --password-stdin",
        "echo [REDACTED] | base64 -d | docker login --password-stdin",
    ),
    ("echo şifrem1 | sudo -S ls", "echo [REDACTED] | sudo -S ls"),
    (
        "echo ada:kelebek | sudo chpasswd",
        "echo [REDACTED] | sudo chpasswd",
    ),
    ("sudo -S ls <<< kelebek", "sudo -S ls <<< [REDACTED]"),
    (
        "kubectl create secret generic db --from-literal=pw=kelebek",
        "kubectl create secret generic db --from-literal=pw=[REDACTED]",
    ),
    (
        "kubectl create secret generic db --from-literal kod=4271",
        "kubectl create secret generic db --from-literal kod=[REDACTED]",
    ),
    (
        "helm install a b --set pw=kelebek,db.pwd=deniz",
        "helm install a b --set pw=[REDACTED],db.pwd=[REDACTED]",
    ),
    ("DB_PW=kelebek ./a", "DB_PW=[REDACTED] ./a"),
    // Headers.
    (
        "curl -H \"Authorization: Bearer abc.def.ghi\" https://api.ornek.com/v1/items",
        "curl -H \"Authorization: Bearer [REDACTED]\" https://api.ornek.com/v1/items",
    ),
    (
        "Authorization: Bearer sample",
        "Authorization: Bearer [REDACTED]",
    ),
    (
        "Authorization: Basic YWRhOmh1bnRlcjI=",
        "Authorization: Basic [REDACTED]",
    ),
    (
        r#"{"Authorization": "Bearer abcdefgh", "Accept": "*/*"}"#,
        r#"{"Authorization": "Bearer [REDACTED]", "Accept": "*/*"}"#,
    ),
    (
        "Set-Cookie: sid=abc123; Path=/; HttpOnly",
        "Set-Cookie: [REDACTED]",
    ),
    ("X-Api-Key: 9f8e7d6c5b", "X-Api-Key: [REDACTED]"),
    (
        "bearer 9f8e7d6c5b4a ile çağır",
        "bearer [REDACTED] ile çağır",
    ),
    // Addresses stay, what signs somebody in does not.
    (
        "git clone https://x-access-token:abcDEF012345@github.com/a/b.git",
        "git clone https://x-access-token:[REDACTED]@github.com/a/b.git",
    ),
    (
        "https://ghp_ABCDEFGHIJKLMNOPQRST123456@github.com/a/b.git",
        "https://[REDACTED]@github.com/a/b.git",
    ),
    (
        "postgres://app:p4ss/w#rd@db.local:5432/app?sslmode=require",
        "postgres://app:[REDACTED]@db.local:5432/app?sslmode=require",
    ),
    (
        "redis://:hunter2@cache:6379/0",
        "redis://:[REDACTED]@cache:6379/0",
    ),
    (
        "mysql://app:pa'ss|1@db/app olmuyor",
        "mysql://app:[REDACTED]@db/app olmuyor",
    ),
    ("ftp ada:kelebek@localhost", "ftp ada:[REDACTED]@localhost"),
    (
        "root:toor99@10.0.0.4 ile bağlan",
        "root:[REDACTED]@10.0.0.4 ile bağlan",
    ),
    (
        "curl -u admin:hunter2 https://ci.ornek.com/job",
        "curl -u admin:[REDACTED] https://ci.ornek.com/job",
    ),
    (
        "https://ornek.com/dosya?user=ada&access_token=abc&tab=2#ust",
        "https://ornek.com/dosya?user=ada&access_token=[REDACTED]&tab=2#ust",
    ),
    (
        "https://b.s3.amazonaws.com/a.zip?X-Amz-Expires=900&X-Amz-Signature=9f8e7d6c5b4a",
        "https://b.s3.amazonaws.com/a.zip?X-Amz-Expires=900&X-Amz-Signature=[REDACTED]",
    ),
    (
        // Made up, but GitHub takes it for a real one when it stands there in one piece.
        concat!(
            "https://hooks.slack",
            ".com/services/T00000000/B00000000/aB3dE5fG7hJ9kL1mN3pQ5rS7"
        ),
        "https://hooks.slack.com/services/[REDACTED]",
    ),
    (
        "https://api.telegram.org/bot123456789:AAE4k9Zx1Qw8Er5Ty2Ui7Op3As6Df0Gh/sendMessage",
        "https://api.telegram.org/bot[REDACTED]/sendMessage",
    ),
    (
        "https://app.ornek.com/reset-password/3f9a8b7c6d5e4f3a adresini aç",
        "https://app.ornek.com/reset-password/[REDACTED] adresini aç",
    ),
    (
        "https://discord.com/api/webhooks/112233445566778899/aB3dE5fG7hJ9kL1mN3pQ5rS7",
        "https://discord.com/api/webhooks/[REDACTED]",
    ),
    (
        "http://kutu.tail99999.ts.net:8080/panel açılmıyor",
        "http://[REDACTED]:8080/panel açılmıyor",
    ),
    (
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIabc ada@mac",
        "ssh-ed25519 [REDACTED]",
    ),
    // Whole blocks, also when their end was cut off.
    (
        "Bak:\n-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0B\nAQEFAASC\n-----END PRIVATE KEY-----\nbunu kullan",
        "Bak:\n[REDACTED]\nbunu kullan",
    ),
    (
        r#"{"private_key":"-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkq\n-----END PRIVATE KEY-----\n","a":1}"#,
        r#"{"private_key":"[REDACTED]\n","a":1}"#,
    ),
    (
        "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQ",
        "[REDACTED]",
    ),
    (
        "Dosya `-----BEGIN PRIVATE KEY-----` satırıyla başlamalı.",
        "Dosya `[REDACTED]` satırıyla başlamalı.",
    ),
];

/// Everyday sentences of a chat about programming. Nothing in them is a secret.
const SHOWN: &[&str] = &[
    "SSH tarafında kapatma yok ([resources.rs](file:///Users/ada/Desktop/app/src/suite/resources.rs)), bak",
    "Belge: https://docs.rs/iced/0.14.0/iced/widget/index.html#modules",
    "https://github.com/a/b/commit/de6879fa0123456789abcdef0123456789abcdef",
    "https://www.figma.com/file/aB3dE5fG7hJ9kL1mN3pQ5r/Tasarim?node-id=1-2",
    "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
    "http://localhost:3000/?page=2&tab=token ve http://192.168.1.5:8080/",
    "vscode://file/Users/ada/app/src/secrets.rs:198",
    "ssh://git@github.com/a/b.git ya da git@github.com:a/b.git",
    "Bana ada@ornek.com adresinden yaz, mailto:ada@ornek.com",
    "task-notification gelince devam et, disk-dolu ve risk-free kalsın",
    "Cookie bandını kaldırdım, cookie: true kaldı",
    "max_tokens=4096, token: 12.345, yaklaşık 3000 token, Token: 12k",
    "Token tasarrufu: %40, tokens: 1200, TOKEN_LIMIT=4096",
    "password alanını forma ekle, şifre sıfırlama sayfası hazır",
    "Şifremi unuttum bağlantısı şifre alanının altında dursun",
    "Şifre: en az 8 karakter olmalı ve büyük harf içermeli",
    "Password: required",
    "password is required and the password is not stored",
    "Şifreleme: AES-256 kullanıyoruz",
    "secret, token ve api key kelimeleri geçen mesaj atılmasın",
    "password: String,",
    "    pub token: Option<String>,",
    "let token = read_token()?;",
    "let secret = std::env::var(\"SECRET\")?;",
    "password = user.password",
    "const secret = process.env.SECRET;",
    "connect(password=cfg.password, port=22)",
    "f(token=token)",
    "Authorization: Bearer $TOKEN",
    "Authorization başlığını her istekte gönder",
    "Bearer token kullan",
    "token: ${{ secrets.GITHUB_TOKEN }}",
    "PASSWORD=<password> ve api_key=\"your-api-key\", SECRET=***",
    "secret_findings: Vec<Finding>, token_count = 5",
    "session_id alanını ekledim, primary key: id, key: value",
    "12:30'da başla, src/secrets.rs:198 satırına bak",
    "`password` alanı `type=\"password\"` olsun",
    "Token okuma Utf8PathBufExtensionTraitV2 içinde",
    "secret için node:20@sha256:9f86d081884c7d659a2feaa0c55ad015 kullan",
    "| alan | tür |\n| password | string |\n| token | metin |",
    "Token:\n- önbellekten okunur\n- süresi dolunca yenilenir",
    "Merhaba 🌍, İşlem tamam",
    // A template without values: each line has a name of its own.
    "GITHUB_TOKEN=\nDATABASE_URL=\nDB_PASSWORD=\nPORT=3000\nS3_BUCKET=yedek1",
    "password=\nhost=db1\napi.token=\n#Posta1\nsecret=\nmail.fromName=ada1",
    // Programs.
    r#""password": { "type": "string", "minLength": 8 }"#,
    "\"password\": {\n  \"type\": \"string\"\n}",
    r#"<input type="password" name="password" placeholder="Şifre">"#,
    "password = Column(String(255), nullable=False)",
    "password VARCHAR(255) NOT NULL",
    "password: z.string().min(8),",
    "const [password, setPassword] = useState(\"\");",
    "if (password.length < 8 || password != other) {",
    "if password == confirmPassword {",
    "password: ${DB_PASSWORD}",
    "password_hash = bcrypt(password)",
    "secretKeyRef:\n  name: db\n  key: password",
    "tokenizer: cl100k_base, token_type: \"bearer\"",
    "cancellation_token: CancellationToken,",
    "csrf_token = read_csrf()",
    "token => next(token), key={item.id}",
    "tokens = [1, 2], password = [",
    "pass: 1075, fail: 0, passed: 12",
    "Authorization: Bearer <token> gönder, \"Authorization\": \"Bearer \" + token",
    "headers = {'Authorization': f'Bearer {token}'}",
    "Cookie: SameSite=Lax; Secure ekle",
    "the password is visible, the token is expired",
    "add the password to config and the api key to settings",
    "Şifre 192.168.1.20 için, parola 28.12.2026 tarihinde değişti",
    // Words that only look like a value.
    "Şifre argon2id ile saklanıyor, password SHA-256 değil, jwt: RS256, token v2.0.1",
    "Şifre `auth2.rs` içinde, parola `hashPassword()` ile, password `reset_token` alanı",
    "password alanının rengi #ff5733 olsun, şifre kapsamı %100'lük, bcrypt@5.1.0 ve node@20",
    "mail:ada@ornek.com, E-posta:ada@ornek.com, npm:react@18.2.0, npm:react@latest",
    "Şifreli bağlantı ve şifresiz giriş 2024a ile geldi",
    "<Login password={password} token={token} />, f\"password={password}&x=1\"",
    "input[type=\"password\"]:focus { color: red }",
    "<input name=password type=text>",
    "password: value, password: e.target.value, password=%s, password=?",
    "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLrAXtmErZgOeiKm4sgNOknGvNjby9efdf",
    "Token sayacı TokenKind2 türünde, api key v2",
    // The same letters mean something else to most programs.
    "docker run -d -p 8080:80 -p 127.0.0.1:443:443 nginx",
    "docker run --name mongo -p 27017:27017 mongo",
    "docker run --name mysql -p3306:3306 mysql:8",
    "docker compose -p kargo up && docker login kayit.ornek.com",
    "docker login && docker run -p 8080 nginx",
    "docker login -u ada -p $PAROLA",
    "mkdir -p a/b && cp -a x y && grep -a x y",
    "sshpass -e ssh -p 22 ada@db",
    "ssh -p 22 ada@db ve scp -P 22 a db:b",
    "redis-cli -h db -p 6379 ping",
    "mysql -u root -p kargo < a.sql",
    "zip -r a.zip b && unzip -p a.zip b/c.txt",
    "tar -P -cf a.tar b, gzip -P x",
    "curl -su \"$KULLANICI:$PAROLA\" -o a:b https://ornek.com",
    "psql -U ada -p 5432 kargo",
    "python -u a.py x:y",
    "ssh-keygen -t ed25519 -N \"\" -f a",
    "echo merhaba | sudo tee /etc/a",
    "echo merhaba | sudo grep -S a",
    "echo $PAROLA | sudo -S ls",
    "printf '%s' \"$PAROLA\" | docker login --password-stdin",
    "echo bitti; cat a | sudo -S ls",
    "cat ~/a | docker login --password-stdin",
    "PWD=/Users/ada/kargo OLDPWD=/tmp ./a",
    "PWD=~/kargo",
    "kubectl create configmap a --from-literal=renk=mavi",
    "pwm=128, pw = width",
    // Links that somebody shares to be opened.
    "key tasarımı: https://www.figma.com/file/aB3dE5fG7hJ9kL1mN3pQ5r/Tasarim",
    "https://docs.google.com/document/d/1aB2cD3eF4gH5iJ6kL7mN8oP9qR0sT1u/edit?tab=t.0",
    "https://ornek.com/oauth?client_id=my-app&redirect_uri=http://localhost:3000/cb&scope=read",
    "https://docs.ornek.com/api/tokens/2024-06-01-overview",
    "",
];

#[test]
fn a_value_is_hidden_and_the_words_around_it_stay() {
    let wrong = HIDDEN.iter().filter(|(text, told)| mask(text) != *told);
    let wrong: Vec<_> = wrong.map(|(text, told)| (text, told, mask(text))).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn sentences_without_a_secret_go_along_as_they_are() {
    let same = |text: &str| matches!(mask(text), Cow::Borrowed(told) if told == text);
    let wrong = SHOWN.iter().filter(|text| !same(text));
    let wrong: Vec<_> = wrong.map(|text| (text, mask(text))).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The window looks at a message once more with `scan` before it goes out. It must not ask
/// about something that is hidden already.
#[test]
fn nothing_is_left_to_find_and_a_second_look_changes_nothing() {
    let all = HIDDEN
        .iter()
        .map(|(text, _)| *text)
        .chain(SHOWN.iter().copied());
    let all: Vec<_> = all.collect();
    for text in all
        .iter()
        .copied()
        .chain([all.join("\n").as_str(), &all.join(" ")])
    {
        let told = mask(text);
        assert!(scan(&told).is_empty(), "{told}");
        assert_eq!(mask(&told), told);
    }
}

/// A chat can break off in the middle of a key.
#[test]
fn a_text_can_end_anywhere() {
    for text in HIDDEN.iter().map(|(text, _)| text).chain(SHOWN) {
        for (end, _) in text.char_indices() {
            let told = mask(&text[..end]).into_owned();
            assert!(scan(&told).is_empty(), "{told}");
            assert_eq!(mask(&told), told);
        }
    }
}

/// Such a line can be pasted. The window waits as long as it is looked at.
#[test]
fn a_line_of_nothing_but_names_takes_no_time() {
    for part in [
        "_KEY=",
        "X_SECRET=",
        "key=\"",
        "şifre: ",
        "password=x&",
        "a:",
        "x@",
    ] {
        // As much as is looked at of a message.
        let text = part.repeat(16 * 1024 / part.len());
        let start = std::time::Instant::now();
        assert!(scan(&mask(&text)).is_empty());
        let took = start.elapsed();
        assert!(took.as_secs() < 4, "{part} {took:?}");
    }
    // The end of a long value is found all the same.
    let key = "aB3/".repeat(900);
    assert_eq!(
        mask(&format!("API_KEY={key}&b=1 ve son")),
        format!("API_KEY={MARK}&b=1 ve son")
    );
}

/// Whatever comes together by chance, no key gets through and no cut splits a letter.
#[test]
fn chance_never_breaks_it() {
    const BITS: [&str; 40] = [
        "password",
        "şifre",
        "ŞİFRE",
        "token",
        "Authorization",
        "Bearer",
        "cookie",
        "api",
        "key",
        "KEY",
        "_",
        "-",
        "--",
        ":",
        "=",
        "=>",
        "::",
        "://",
        "@",
        "\"",
        "'",
        "`",
        "\\",
        "(",
        ")",
        "[",
        "]",
        "|",
        "*",
        " ",
        "\n",
        "\r\n",
        "🌍",
        "İ",
        "-----BEGIN ",
        "PRIVATE KEY-----",
        "-----END ",
        "hunter2",
        " ghp_ABCDEFGHIJKLMNOPQRST123456",
        MARK,
    ];
    let mut seed = 0x9e37_79b9_u32;
    for _ in 0..20_000 {
        let mut text = String::new();
        for _ in 0..12 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            text.push_str(BITS[seed as usize % BITS.len()]);
        }
        let told = mask(&text).into_owned();
        assert!(!told.contains("ghp_ABC"), "{text:?} {told:?}");
        assert!(scan(&told).is_empty(), "{text:?} {told:?}");
    }
}

#[test]
fn a_command_of_odd_pieces_is_read_to_its_end() {
    const BITS: [&str; 26] = [
        "echo ",
        "printf ",
        "sudo ",
        "-S ",
        "|",
        "docker ",
        "login ",
        "-p",
        "-p ",
        "curl ",
        "-u",
        "zip -rP",
        "ş",
        "\"",
        "'",
        "\\",
        "\n",
        " ",
        "=",
        ":",
        "%s",
        "<<<",
        "secret ",
        "--from-literal",
        "-pass pass:",
        MARK,
    ];
    let mut seed = 0x9e37_79b9_u32;
    for _ in 0..20_000 {
        let mut text = String::new();
        for _ in 0..12 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            text.push_str(BITS[seed as usize % BITS.len()]);
        }
        let told = mask(&text).into_owned();
        // Only values go, and none of these has a second line.
        assert!(
            told.matches('\n').count() == text.matches('\n').count(),
            "{text:?} {told:?}"
        );
    }
}
