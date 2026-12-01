//! Dates and times in the device's own format, through the browser's
//! `Intl.DateTimeFormat` (present since Chromium 24, so on every supported
//! TV). The words and order follow the device's language and region ("12 Oct
//! 14:05" in the UK, "Oct 12, 2:05 PM" in the US, "12. Okt., 14:05" in
//! Germany), while Lumara's own text stays in its catalogue.
//!
//! Off the web this returns `None` and callers fall back to their English
//! form; native shells add their own in Phases 9 to 11.

/// Formats `epoch_ms` (local time zone) with `Intl.DateTimeFormat` options
/// given as `(name, value)` pairs, e.g. `[("day", "numeric"), ("month",
/// "short")]`. Formatters are kept per option set: building one is far
/// slower than using it, and a calendar asks for dozens per render.
pub fn format_date(epoch_ms: f64, options: &[(&str, &str)]) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        use std::cell::RefCell;
        use std::collections::HashMap;
        use wasm_bindgen::JsValue;
        thread_local! {
            static CACHE: RefCell<HashMap<String, js_sys::Function>> = RefCell::new(HashMap::new());
        }
        let key: String = options.iter().map(|(k, v)| format!("{k}={v};")).collect();
        let format = CACHE.with(|c| c.borrow().get(&key).cloned()).or_else(|| {
            let opts = js_sys::Object::new();
            for (k, v) in options {
                js_sys::Reflect::set(&opts, &JsValue::from_str(k), &JsValue::from_str(v)).ok()?;
            }
            // No locale list: the device's own language and region.
            let mut dtf = js_sys::Intl::DateTimeFormat::new(&js_sys::Array::new(), &opts);
            // A "numeric" hour reads "0:10" on 24-hour clocks, where people
            // expect "00:10"; 12-hour clocks keep "2:05 PM" (not "02:05 PM").
            let numeric_hour = options.iter().any(|(k, v)| *k == "hour" && *v == "numeric");
            let hour12 =
                js_sys::Reflect::get(&dtf.resolved_options(), &JsValue::from_str("hour12"))
                    .ok()
                    .and_then(|v| v.as_bool());
            if numeric_hour && hour12 == Some(false) {
                js_sys::Reflect::set(
                    &opts,
                    &JsValue::from_str("hour"),
                    &JsValue::from_str("2-digit"),
                )
                .ok()?;
                dtf = js_sys::Intl::DateTimeFormat::new(&js_sys::Array::new(), &opts);
            }
            let f = dtf.format();
            CACHE.with(|c| c.borrow_mut().insert(key.clone(), f.clone()));
            Some(f)
        })?;
        let date = js_sys::Date::new(&JsValue::from_f64(epoch_ms));
        if date.get_time().is_nan() {
            return None;
        }
        format.call1(&JsValue::NULL, &date).ok()?.as_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (epoch_ms, options);
        None
    }
}

/// `value` with between `min_digits` and `max_digits` decimals, in the
/// device's own number format ("1.5" in the US, "1,5" in Germany). `None`
/// off the web.
pub fn format_number(value: f64, min_digits: u8, max_digits: u8) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        use std::cell::RefCell;
        use std::collections::HashMap;
        use wasm_bindgen::JsValue;
        thread_local! {
            static CACHE: RefCell<HashMap<(u8, u8), js_sys::Intl::NumberFormat>> = RefCell::new(HashMap::new());
        }
        let nf = CACHE
            .with(|c| c.borrow().get(&(min_digits, max_digits)).cloned())
            .or_else(|| {
                let opts = js_sys::Object::new();
                js_sys::Reflect::set(
                    &opts,
                    &JsValue::from_str("minimumFractionDigits"),
                    &JsValue::from_f64(min_digits.into()),
                )
                .ok()?;
                js_sys::Reflect::set(
                    &opts,
                    &JsValue::from_str("maximumFractionDigits"),
                    &JsValue::from_f64(max_digits.into()),
                )
                .ok()?;
                let nf = js_sys::Intl::NumberFormat::new(&js_sys::Array::new(), &opts);
                CACHE.with(|c| c.borrow_mut().insert((min_digits, max_digits), nf.clone()));
                Some(nf)
            })?;
        nf.format()
            .call1(&JsValue::NULL, &JsValue::from_f64(value))
            .ok()?
            .as_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (value, min_digits, max_digits);
        None
    }
}
