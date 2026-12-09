//! Stand-ins for engines that are not merged yet, with the API their threads
//! announced. Each goes away when the real crate lands: `xlsxread` (R2-01)
//! and `tablediff` (R2-02).
pub mod tablediff;
pub mod xlsxread;
