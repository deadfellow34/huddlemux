#[path = "packaging/far.rs"]
mod far;
#[path = "packaging/stamp.rs"]
mod stamp;

fn main() {
    let program = stamp::Program {
        file: "huddlemux-desktop",
        title: "Huddlemux Desktop",
        about: "Asistanlarınla tek pencerede sohbet eder.",
    };
    let version = stamp::stamp("..", &program);
    far::pack(&version);
}
