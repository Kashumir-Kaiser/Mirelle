#[path = "../resources.rs"]
mod resources;

fn main() {
    resources::compile(
        "mirelle-worker",
        "Mirelle file worker",
        "worker.manifest",
        None,
    );
}
