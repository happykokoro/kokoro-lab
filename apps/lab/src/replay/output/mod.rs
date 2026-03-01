mod result_collector;
mod result_formatter;

pub use result_collector::collect_results;
pub(super) use result_formatter::{print_results, write_detail_log};
