use adblock::lists::{FilterSet, ParseOptions};

/// Bundled equivalents of EasyList, EasyPrivacy, uBlock filters, uBlock
/// badware risks, and Peter Lowe's list, plus Anarc's starter rules.
pub(super) fn filter_set() -> FilterSet {
    let mut filters = FilterSet::new(false);
    for text in [
        include_str!("../../assets/filters/easylist.txt"),
        include_str!("../../assets/filters/easyprivacy.txt"),
        include_str!("../../assets/filters/ublock-filters.txt"),
        include_str!("../../assets/filters/ublock-badware.txt"),
        include_str!("../../assets/filters/pgl.txt"),
        include_str!("../../assets/filters/anarc.txt"),
    ] {
        filters.add_filter_list(text.to_owned(), ParseOptions::default());
    }
    filters
}
