//! The draft and its accessible presentation can be exercised without a desktop.
#[cfg(any(windows, test))]
mod atlas;
pub mod draft;
#[cfg(any(windows, test))]
mod palette;
pub mod panel;
#[cfg(any(windows, test))]
mod range_field;
pub mod viewport;
#[cfg(windows)]
pub mod win;

#[cfg(test)]
mod tests;
