#[path = "desktop/packaging/stamp.rs"]
mod stamp;

fn main() {
    let program = stamp::Program {
        file: "huddlemux",
        title: "Huddlemux terminal uygulaması",
        about: "Asistanlarınla terminalde sohbet eder.",
    };
    stamp::stamp(".", &program);
}
