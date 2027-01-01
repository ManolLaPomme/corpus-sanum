//! Words for the core's messages.
//!
//! One folder per language under `locales/` (e.g. `locales/fr/`), holding
//! Fluent files (`*.ftl`). Adding a language is adding a folder: nothing in
//! the code changes. A message missing in the chosen language is shown in
//! the fallback language. Numbers, dates and reading direction come from
//! ICU4X (Unicode CLDR data), so a new language gets them too.
//!
//! The special language `qps-ploc` is a fake language: the fallback language's
//! texts, transformed (accented, longer). Any plain text left on screen in that
//! language was written in code instead of the language files.

use chrono::Datelike;
use corpus_core::msg::{Arg, Msg};
use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use intl_memoizer::Memoizable;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use unic_langid::LanguageIdentifier;

pub mod required;

pub const PSEUDO: &str = "qps-ploc";

type Bundle = FluentBundle<FluentResource>;

pub struct I18n {
    /// Chosen language first, then the fallback.
    bundles: Vec<Bundle>,
    pub lang: String,
    /// Value given to every message as `$app` (from the app configuration).
    pub app_name: String,
    date_fmt: Option<icu_datetime::DateTimeFormatter<icu_datetime::fieldsets::YMD>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    LeftToRight,
    RightToLeft,
}

/// Number formatting by ICU4X, cached per language by Fluent's memoizer.
struct IcuNumber(icu_decimal::DecimalFormatter);

impl Memoizable for IcuNumber {
    type Args = ();
    type Error = String;
    fn construct(lang: LanguageIdentifier, _: ()) -> Result<Self, String> {
        let loc: icu_locale::Locale = lang.to_string().parse().map_err(|e| format!("{e:?}"))?;
        icu_decimal::DecimalFormatter::try_new(loc.into(), Default::default())
            .map(IcuNumber)
            .map_err(|e| format!("{e:?}"))
    }
}

fn format_value(v: &FluentValue, m: &intl_memoizer::IntlLangMemoizer) -> Option<String> {
    let FluentValue::Number(n) = v else {
        return None;
    };
    let text = format!("{}", round_display(n.value));
    let d = fixed_decimal::Decimal::try_from_str(&text).ok()?;
    m.with_try_get::<IcuNumber, _, _>((), |f| f.0.format(&d).to_string())
        .ok()
}

/// Numbers are shown with at most two decimals.
fn round_display(x: f64) -> f64 {
    let scale = 100.0; // fixed: display precision, two decimals
    (x * scale).round() / scale
}

fn pseudo(s: &str) -> Cow<'_, str> {
    fluent_pseudo::transform(s, false, true)
}

/// Folders of `dir` that hold at least one `.ftl` file.
pub fn available(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| ftl_files(&e.path()).next().is_some())
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .collect();
    v.sort();
    v
}

fn ftl_files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "ftl"))
        .collect();
    v.sort();
    v.into_iter()
}

/// The folder to use for a language tag: exact, else the same language without region.
pub fn folder_for(dir: &Path, lang: &str) -> Option<String> {
    let avail = available(dir);
    if avail.iter().any(|a| a == lang) {
        return Some(lang.to_string());
    }
    let primary = lang.split(['-', '_']).next().unwrap_or(lang);
    avail.into_iter().find(|a| a == primary)
}

fn load_bundle(dir: &Path, folder: &str, tag: &str, transform: bool) -> Result<Bundle, String> {
    let lid: LanguageIdentifier = tag.parse().map_err(|e| format!("{tag}: {e:?}"))?;
    let mut b = Bundle::new(vec![lid]);
    b.set_use_isolating(false);
    b.set_formatter(Some(format_value));
    if transform {
        b.set_transform(Some(pseudo));
    }
    for f in ftl_files(&dir.join(folder)) {
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let res =
            FluentResource::try_new(text).map_err(|(_, e)| format!("{}: {e:?}", f.display()))?;
        b.add_resource(res)
            .map_err(|e| format!("{}: {e:?}", f.display()))?;
    }
    Ok(b)
}

impl I18n {
    /// Load `lang` (with `fallback` behind it) from the language folders in `dir`.
    pub fn load(dir: &Path, lang: &str, fallback: &str, app_name: &str) -> Result<I18n, String> {
        let mut bundles = vec![];
        let (tag, date_tag) = if lang == PSEUDO {
            bundles.push(load_bundle(dir, fallback, fallback, true)?);
            (PSEUDO.to_string(), fallback.to_string())
        } else {
            let folder =
                folder_for(dir, lang).ok_or_else(|| format!("no language folder for {lang}"))?;
            bundles.push(load_bundle(dir, &folder, lang, false)?);
            if folder != fallback {
                bundles.push(load_bundle(dir, fallback, fallback, false)?);
            }
            (lang.to_string(), lang.to_string())
        };
        let date_fmt = date_tag.parse::<icu_locale::Locale>().ok().and_then(|l| {
            icu_datetime::DateTimeFormatter::try_new(
                l.into(),
                icu_datetime::fieldsets::YMD::medium(),
            )
            .ok()
        });
        Ok(I18n {
            bundles,
            lang: tag,
            app_name: app_name.into(),
            date_fmt,
        })
    }

    /// Reading direction of the language (from Unicode data).
    pub fn direction(&self) -> Direction {
        let ld = icu_locale::LocaleDirectionality::new_common();
        let lid: Option<icu_locale::LanguageIdentifier> = self.lang.parse().ok();
        match lid.and_then(|l| ld.get(&l)) {
            Some(icu_locale::Direction::RightToLeft) => Direction::RightToLeft,
            _ => Direction::LeftToRight,
        }
    }

    /// Is the message (or `id.attribute`) defined in the chosen language itself?
    pub fn has_own(&self, id: &str) -> bool {
        find(&self.bundles[..1], id).is_some()
    }

    /// Is the message (or `id.attribute`) defined in the chosen or the fallback language?
    pub fn has(&self, id: &str) -> bool {
        find(&self.bundles, id).is_some()
    }

    /// Words of a message without values. `id` may be `message.attribute`.
    pub fn text(&self, id: &str) -> String {
        self.render(&Msg::new(id))
    }

    /// Words of a message with its values. An unknown message shows its id between brackets.
    pub fn render(&self, m: &Msg) -> String {
        let Some((bundle, pattern)) = find(&self.bundles, &m.id) else {
            return format!("[{}]", m.id);
        };
        let mut args = FluentArgs::new();
        args.set("app", FluentValue::from(self.app_name.clone()));
        for (k, v) in &m.args {
            let value = match v {
                Arg::Num(n) => FluentValue::from(*n),
                Arg::Text(t) => FluentValue::from(t.clone()),
                Arg::Date(d) => FluentValue::from(self.date(*d)),
                Arg::Msg(inner) => FluentValue::from(self.render(inner)),
            };
            args.set(k.clone(), value);
        }
        let mut errors = vec![];
        bundle
            .format_pattern(pattern, Some(&args), &mut errors)
            .to_string()
    }

    /// A date in the language's medium format.
    pub fn date(&self, d: chrono::NaiveDate) -> String {
        let text = match (
            &self.date_fmt,
            icu_calendar::Date::try_new_iso(d.year(), d.month() as u8, d.day() as u8),
        ) {
            (Some(f), Ok(date)) => f.format(&date).to_string(),
            _ => d.to_string(),
        };
        if self.lang == PSEUDO {
            pseudo(&text).into_owned()
        } else {
            text
        }
    }
}

fn find<'a>(
    bundles: &'a [Bundle],
    id: &str,
) -> Option<(&'a Bundle, &'a fluent_syntax::ast::Pattern<&'a str>)> {
    let (msg_id, attr) = match id.split_once('.') {
        Some((m, a)) => (m, Some(a)),
        None => (id, None),
    };
    for b in bundles {
        if let Some(m) = b.get_message(msg_id) {
            let p = match attr {
                Some(a) => m.get_attribute(a).map(|x| x.value()),
                None => m.value(),
            };
            if let Some(p) = p {
                return Some((b, p));
            }
        }
    }
    None
}

/// Parse a Fluent file and list its (message id, attribute) entries and the variables each uses.
pub fn entries(text: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
    fn vars(p: &Pattern<&str>, out: &mut Vec<String>) {
        for e in &p.elements {
            if let PatternElement::Placeable { expression } = e {
                expr(expression, out);
            }
        }
    }
    fn expr(e: &Expression<&str>, out: &mut Vec<String>) {
        match e {
            Expression::Inline(i) => inline(i, out),
            Expression::Select { selector, variants } => {
                inline(selector, out);
                for v in variants {
                    vars(&v.value, out);
                }
            }
        }
    }
    fn inline(i: &InlineExpression<&str>, out: &mut Vec<String>) {
        match i {
            InlineExpression::VariableReference { id } => out.push(id.name.to_string()),
            InlineExpression::Placeable { expression } => expr(expression, out),
            InlineExpression::FunctionReference { arguments, .. } => {
                for a in &arguments.positional {
                    inline(a, out);
                }
            }
            _ => {}
        }
    }
    let res = fluent_syntax::parser::parse(text).map_err(|(_, e)| format!("{e:?}"))?;
    let mut out = vec![];
    for e in &res.body {
        if let Entry::Message(m) = e {
            let mut v = vec![];
            if let Some(p) = &m.value {
                vars(p, &mut v);
            }
            v.sort();
            v.dedup();
            out.push((m.id.name.to_string(), v));
            for a in &m.attributes {
                let mut v = vec![];
                vars(&a.value, &mut v);
                v.sort();
                v.dedup();
                out.push((format!("{}.{}", m.id.name, a.id.name), v));
            }
        }
    }
    Ok(out)
}

/// All entries of a language folder.
pub fn folder_entries(dir: &Path, lang: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let mut all = vec![];
    for f in ftl_files(&dir.join(lang)) {
        let text = std::fs::read_to_string(&f).map_err(|e| e.to_string())?;
        all.extend(entries(&text).map_err(|e| format!("{}: {e}", f.display()))?);
    }
    all.sort();
    Ok(all)
}
