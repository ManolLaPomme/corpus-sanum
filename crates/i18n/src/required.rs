//! Every message id the core can ask for, built from the core itself
//! (actions, fields, lists, settings, units, shipped data).

use corpus_core::actions::catalogue;
use corpus_core::catalog::Catalog;
use corpus_core::schema::enum_labels;
use corpus_core::settings::SettingsCatalog;

pub fn required_ids() -> Vec<String> {
    let mut v = vec![];
    for a in catalogue() {
        v.push(a.label_id());
        v.push(format!("{}.help", a.label_id()));
        enum_labels(&a.fields, &mut v);
    }
    for s in &SettingsCatalog::shipped().items {
        v.push(s.label_id());
        v.push(format!("{}.help", s.label_id()));
        v.push(format!("unit-{}", s.unit.replace('_', "-")));
    }
    for (id, attr) in Catalog::get().message_ids() {
        v.push(match attr {
            Some(a) => format!("{id}.{a}"),
            None => id,
        });
    }
    v.sort();
    v.dedup();
    v
}
