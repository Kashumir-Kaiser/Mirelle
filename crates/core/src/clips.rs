//! One storyboard, shared by the build-time rasterizer and the event clock.
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
#[repr(u8)]
pub enum Pose {
    #[default]
    Read,
    Look,
    Turn,
    Work,
    Saved,
    Attention,
}

pub const FRAME_MS: u32 = 100;
pub const CLIPS: [(Pose, &str, u8); 6] = [
    (Pose::Read, "read", 1),
    (Pose::Look, "look", 2),
    (Pose::Turn, "turn", 6),
    (Pose::Work, "work", 1),
    (Pose::Saved, "saved", 8),
    (Pose::Attention, "attention", 1),
];
