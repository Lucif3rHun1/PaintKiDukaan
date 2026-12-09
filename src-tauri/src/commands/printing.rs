use serde::{Deserialize, Serialize};

use crate::commands::auth::AppState;
use crate::error::{AppError, AppResult};
use crate::security::ipc_auth;

const ESC: u8 = 0x1B;
const GS: u8 = 0x1D;
const LF: u8 = 0x0A;

const WIDTH_80MM: usize = 48;
const WIDTH_58MM: usize = 32;
const MAX_LINE_LEN: usize = 256;
const MAX_FIELD_LEN: usize = 512;
const MAX_ITEMS: usize = 500;

/// Pre-formatted line item for a thermal receipt.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ReceiptPayment {
    pub mode: String,
    pub amount: String,
}

/// Pre-formatted line item for a thermal receipt.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ReceiptItem {
    pub name: String,
    pub sku: Option<String>,
    pub qty: String,
    pub unit: String,
    pub unit_price: String,
    pub line_total: String,
    pub line_discount: Option<String>,
}

/// Everything the backend needs to lay out a receipt in ESC/POS.
/// All monetary values are pre-formatted strings so the frontend controls
/// currency symbol and locale.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ReceiptData {
    pub shop_name: String,
    pub shop_address: Option<String>,
    pub shop_phone: Option<String>,
    pub shop_gstin: Option<String>,
    pub header: Option<String>,
    pub footer: Option<String>,
    pub terms: Option<String>,
    pub paper_size: Option<String>, // "thermal-58mm" | "thermal-80mm"
    pub sale_number: String,
    pub created_at: i64,
    pub customer_name: Option<String>,
    pub items: Vec<ReceiptItem>,
    pub subtotal: String,
    pub discount: String,
    pub total: String,
    #[serde(default)]
    pub refund_total: Option<String>,
    #[serde(default)]
    pub net_total: Option<String>,
    pub paid: String,
    pub due: String,
    pub payments: Vec<ReceiptPayment>,
}

#[derive(Debug)]
struct EscPosBuilder {
    width: usize,
    buf: Vec<u8>,
}

impl EscPosBuilder {
    fn new(width: usize) -> Self {
        let mut buf = Vec::new();
        buf.extend_from_slice(&[ESC, b'@']); // initialize
        buf.extend_from_slice(&[ESC, b't', 0x00]); // ESC t 0 = Code page 437
        Self { width, buf }
    }

    fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    fn raw(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    fn text(&mut self, s: &str) {
        // The head was switched to code page 437, whose low half is ASCII.
        // Fold one char to exactly one ASCII byte so the byte count equals the
        // char count every column calculation here assumed — otherwise a
        // Devanagari shop name or a pasted en dash silently pushes the amount
        // column right and wraps the line.
        self.buf.extend(s.chars().map(|c| fold_to_ascii(c) as u8));
    }

    fn line(&mut self, s: &str) {
        self.text(s);
        self.buf.push(LF);
    }

    fn wrapped_line(&mut self, s: &str) {
        let mut chars = s.chars().peekable();
        while chars.peek().is_some() {
            let line: String = chars.by_ref().take(self.width).collect();
            self.line(&line);
        }
    }

    fn bold_on(&mut self) {
        self.raw(&[ESC, b'!', 0x08]);
    }

    fn bold_off(&mut self) {
        self.raw(&[ESC, b'!', 0x00]);
    }

    fn align(&mut self, a: u8) {
        self.raw(&[ESC, b'a', a]); // 0=left, 1=center, 2=right
    }

    fn feed(&mut self, n: u8) {
        self.raw(&[ESC, b'd', n]);
    }

    fn cut(&mut self) {
        // GS V 66 0 : partial cut and feed to cutting position
        self.raw(&[GS, b'V', 0x42, 0x00]);
    }

    fn separator(&mut self) {
        self.line(&"-".repeat(self.width));
    }

    fn center(&mut self, s: &str) {
        let s = visible_chars(s, self.width);
        let pad = self.width.saturating_sub(s.chars().count());
        let left = pad / 2;
        self.line(&format!("{}{}", " ".repeat(left), s));
    }

    fn two_col(&mut self, left: &str, right: &str) {
        let right = visible_chars(right, self.width);
        let right_len = right.chars().count();
        let left = visible_chars(left, self.width.saturating_sub(right_len + 1));
        let left_len = left.chars().count();
        let gap = self.width.saturating_sub(left_len + right_len);
        self.line(&format!("{}{}{}", left, " ".repeat(gap), right));
    }
}

/// Map one char to one printable ASCII char. Typographic punctuation the shop
/// gets from Windows autocorrect and pasted supplier catalogues keeps its
/// meaning; anything else outside ASCII becomes '?' rather than mojibake.
fn fold_to_ascii(c: char) -> char {
    match c {
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-', // ‐ – — −
        '\u{2018}' | '\u{2019}' | '\u{201B}' | '\u{2032}' => '\'',
        '\u{201C}' | '\u{201D}' | '\u{2033}' => '"',
        '\u{2026}' => '.', // …
        '\u{00A0}' | '\u{2007}' | '\u{202F}' => ' ',
        c if c.is_ascii() => c,
        _ => '?',
    }
}

fn format_ms_date(ms: i64) -> String {
    use chrono::TimeZone;
    chrono::Utc
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

fn visible_chars(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect::<String>()
}

fn sanitize(s: &str, max: usize) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max)
        .collect::<String>()
}

fn has_measured_quantity(unit: &str) -> bool {
    // The POS appends the basis quantity as "<sell unit> (<quantity> <basis code>)".
    unit.rsplit_once(" (")
        .and_then(|(_, basis)| basis.strip_suffix(')'))
        .and_then(|basis| basis.split_once(' '))
        .is_some_and(|(qty, code)| {
            matches!(code, "sqft" | "m" | "kg") && qty.parse::<f64>().is_ok_and(f64::is_finite)
        })
}

fn to_title_case(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    for (word_index, word) in input.split_whitespace().enumerate() {
        if word_index > 0 {
            output.push(' ');
        }
        let mut letters = String::new();
        let flush_letters = |letters: &mut String, output: &mut String| {
            if letters.is_empty() {
                return;
            }
            if letters.chars().count() <= 3 && letters.chars().all(|c| c.is_ascii_uppercase()) {
                output.push_str(letters);
            } else {
                let mut chars = letters.chars();
                if let Some(first) = chars.next() {
                    output.extend(first.to_uppercase());
                    output.extend(chars.flat_map(char::to_lowercase));
                }
            }
            letters.clear();
        };
        for character in word.chars() {
            if character.is_alphabetic() {
                letters.push(character);
            } else {
                flush_letters(&mut letters, &mut output);
                output.push(character);
            }
        }
        flush_letters(&mut letters, &mut output);
    }
    output
}

/// Validate printer name: 1-64 chars, no path separators, and only the
/// punctuation Windows actually puts in a queue name ("XP-80C (Copy 1)",
/// "EPSON TM-T82 Receipt(Network)", "Brother HL-L2350DW #2").
///
/// This is the single name policy: `printers.rs::validate` calls it too, so a
/// name that cannot be printed to cannot be saved in the first place.
pub fn validate_printer_name(name: &str) -> AppResult<()> {
    if name.contains('\\') || name.contains('/') || name.contains('\0') || name.contains("..") {
        return Err(AppError::Validation(format!(
            "invalid printer_name: {name}"
        )));
    }
    let valid = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || " _.-()#&+,'".contains(c))
        && (1..=64).contains(&name.len());
    if !valid {
        return Err(AppError::Validation(format!(
            "invalid printer_name: {name}"
        )));
    }
    Ok(())
}

fn validate_input(printer_name: &str, data: &ReceiptData) -> AppResult<()> {
    if printer_name.trim().is_empty() {
        return Err(AppError::Validation("printer name is required".into()));
    }
    if printer_name.len() > 128 {
        return Err(AppError::Validation("printer name is too long".into()));
    }
    if data.items.len() > MAX_ITEMS {
        return Err(AppError::Validation("too many receipt items".into()));
    }
    Ok(())
}

pub fn build_receipt(data: ReceiptData) -> Vec<u8> {
    let width = match data.paper_size.as_deref() {
        Some("thermal-58mm") => WIDTH_58MM,
        _ => WIDTH_80MM,
    };
    let mut e = EscPosBuilder::new(width);

    // Header
    e.align(1);
    e.bold_on();
    e.center(&sanitize(&data.shop_name, MAX_LINE_LEN));
    e.bold_off();
    if let Some(a) = data.shop_address {
        e.center(&sanitize(&a, MAX_LINE_LEN));
    }
    if let Some(p) = &data.shop_phone {
        e.center(&sanitize(&format!("Ph: {}", p), MAX_LINE_LEN));
    }
    if let Some(g) = &data.shop_gstin {
        e.center(&sanitize(&format!("GSTIN: {}", g), MAX_LINE_LEN));
    }
    if let Some(h) = data.header {
        e.center(&sanitize(&h, MAX_LINE_LEN));
    }
    e.align(0);
    e.separator();

    // Bill meta
    e.bold_on();
    e.two_col(
        &format!("BILL: {}", data.sale_number),
        &format_ms_date(data.created_at),
    );
    e.bold_off();
    if let Some(c) = data.customer_name {
        e.line(&sanitize(
            &format!("Customer: {}", to_title_case(&c)),
            MAX_LINE_LEN,
        ));
    }
    e.separator();

    // Items
    e.bold_on();
    e.line("ITEM");
    e.bold_off();
    for it in data.items {
        e.line(&sanitize(&to_title_case(&it.name), MAX_LINE_LEN));
        if let Some(ref sku) = it.sku {
            if !sku.is_empty() {
                e.line(&sanitize(&format!("SKU: {}", sku), MAX_LINE_LEN));
            }
        }
        let quantity = format!(
            " {} {}",
            sanitize(&it.qty, MAX_FIELD_LEN),
            sanitize(&it.unit, MAX_FIELD_LEN),
        );
        let rate = sanitize(&it.unit_price, MAX_FIELD_LEN);
        let amount = sanitize(&it.line_total, MAX_FIELD_LEN);
        if has_measured_quantity(&it.unit) {
            if quantity.chars().count() + amount.chars().count() < e.width {
                e.two_col(&quantity, &amount);
            } else {
                e.wrapped_line(&quantity);
                e.two_col("", &amount);
            }
            e.wrapped_line(&format!(" @ {rate}"));
        } else {
            e.two_col(&format!("{quantity} @ {rate}"), &amount);
        }
        if let Some(ref disc) = it.line_discount {
            if !disc.is_empty() && disc != "Rs.0.00" {
                e.two_col("  discount", &format!("-{}", sanitize(disc, MAX_FIELD_LEN)));
            }
        }
    }
    e.separator();

    // Totals
    e.two_col("Subtotal", &sanitize(&data.subtotal, MAX_FIELD_LEN));
    e.two_col("Discount", &sanitize(&data.discount, MAX_FIELD_LEN));
    e.bold_on();
    e.two_col("TOTAL", &sanitize(&data.total, MAX_FIELD_LEN));
    e.bold_off();
    if let Some(refunds) = data.refund_total {
        e.two_col("Refunds", &sanitize(&refunds, MAX_FIELD_LEN));
    }
    if let Some(net) = data.net_total {
        e.two_col("Net total", &sanitize(&net, MAX_FIELD_LEN));
    }
    e.separator();

    // Payments
    e.line("PAYMENTS");
    for p in data.payments {
        e.two_col(
            &sanitize(&p.mode, MAX_FIELD_LEN),
            &sanitize(&p.amount, MAX_FIELD_LEN),
        );
    }
    e.two_col("Paid", &sanitize(&data.paid, MAX_FIELD_LEN));
    e.two_col("Due", &sanitize(&data.due, MAX_FIELD_LEN));

    // Footer
    if data.footer.is_some() || data.terms.is_some() {
        e.separator();
    }
    if let Some(f) = data.footer {
        e.align(1);
        e.line(&sanitize(&f, MAX_LINE_LEN));
        e.align(0);
    }
    if let Some(t) = data.terms {
        e.line(&sanitize(&t, MAX_LINE_LEN));
    }

    e.feed(3);
    e.cut();
    e.into_bytes()
}

#[cfg(target_os = "windows")]
fn print_raw(printer_name: &str, data: &[u8]) -> AppResult<()> {
    use std::ffi::c_void;
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Graphics::Printing::{
        ClosePrinter, EndDocPrinter, EndPagePrinter, OpenPrinterW, StartDocPrinterW,
        StartPagePrinter, WritePrinter, DOC_INFO_1W,
    };

    if printer_name.trim().is_empty() {
        return Err(AppError::Validation("printer name is required".into()));
    }

    let max_attempts = 3u32;
    let mut last_err: Option<std::io::Error> = None;

    for attempt in 1..=max_attempts {
        let name = HSTRING::from(printer_name);
        let mut hprinter = HANDLE::default();

        if attempt > 1 {
            log::warn!("print_raw: retry attempt {attempt}/{max_attempts}");
        }

        let opened = unsafe {
            OpenPrinterW(
                PWSTR(name.as_wide().as_ptr() as *mut _),
                &mut hprinter,
                None,
            )
            .is_ok()
        };

        if !opened || hprinter.is_invalid() {
            last_err = Some(std::io::Error::last_os_error());
            log::error!("print_raw: OpenPrinterW failed on attempt {attempt}");
            if attempt < max_attempts {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            continue;
        }

        let doc_name = HSTRING::from("PaintKiDukaan Receipt");
        let datatype = HSTRING::from("RAW");
        let doc_info = DOC_INFO_1W {
            pDocName: PWSTR(doc_name.as_wide().as_ptr() as *mut _),
            pOutputFile: PWSTR::null(),
            pDatatype: PWSTR(datatype.as_wide().as_ptr() as *mut _),
        };

        let job_id = unsafe { StartDocPrinterW(hprinter, 1, &doc_info) };
        if job_id == 0 {
            last_err = Some(std::io::Error::last_os_error());
            unsafe {
                let _ = ClosePrinter(hprinter);
            }
            log::error!("print_raw: StartDocPrinterW failed on attempt {attempt}");
            if attempt < max_attempts {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            continue;
        }

        if !unsafe { StartPagePrinter(hprinter).as_bool() } {
            last_err = Some(std::io::Error::last_os_error());
            unsafe {
                let _ = EndDocPrinter(hprinter);
                let _ = ClosePrinter(hprinter);
            }
            log::error!("print_raw: StartPagePrinter failed on attempt {attempt}");
            if attempt < max_attempts {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            continue;
        }

        let mut written = 0u32;
        let ok = unsafe {
            WritePrinter(
                hprinter,
                data.as_ptr() as *const c_void,
                data.len() as u32,
                &mut written,
            )
        };

        if !ok.as_bool() || written != data.len() as u32 {
            last_err = Some(std::io::Error::last_os_error());
            unsafe {
                let _ = EndPagePrinter(hprinter);
                let _ = EndDocPrinter(hprinter);
                let _ = ClosePrinter(hprinter);
            }
            log::error!("print_raw: WritePrinter failed on attempt {attempt}");
            if attempt < max_attempts {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            continue;
        }

        // success path
        unsafe {
            let _ = EndPagePrinter(hprinter);
            let _ = EndDocPrinter(hprinter);
            let _ = ClosePrinter(hprinter);
        }
        return Ok(());
    }

    Err(AppError::Io(last_err.unwrap_or_else(|| {
        std::io::Error::other("WritePrinter failed after all retries")
    })))
}

#[cfg(not(target_os = "windows"))]
fn print_raw(_printer_name: &str, _data: &[u8]) -> AppResult<()> {
    Err(AppError::Internal(
        "Thermal printing is only supported on Windows".into(),
    ))
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_print_receipt(
    state: tauri::State<'_, AppState>,
    printer_name: String,
    receipt_data: ReceiptData,
) -> AppResult<()> {
    ipc_auth::authorize("cmd_print_receipt", state.inner())?;
    validate_printer_name(&printer_name)?;
    validate_input(&printer_name, &receipt_data)?;
    let bytes = build_receipt(receipt_data);
    log::info!(
        "cmd_print_receipt: sending {} bytes to printer '{}'",
        bytes.len(),
        printer_name
    );
    print_raw(&printer_name, &bytes)
}

#[tauri::command(rename_all = "snake_case")]
pub fn cmd_print_receipt_dev(
    state: tauri::State<'_, AppState>,
    sale_id: i64,
    pdf_base64: String,
) -> AppResult<String> {
    ipc_auth::authorize("cmd_print_receipt_dev", state.inner())?;

    #[cfg(target_os = "windows")]
    {
        let _ = (sale_id, pdf_base64);
        Err(AppError::Internal(
            "cmd_print_receipt_dev is a macOS/Linux dev fallback; on Windows use cmd_print_receipt"
                .into(),
        ))
    }

    #[cfg(not(target_os = "windows"))]
    {
        use base64::{engine::general_purpose, Engine as _};
        use std::io::Write;
        let bytes = general_purpose::STANDARD
            .decode(pdf_base64.as_bytes())
            .map_err(|e| AppError::Validation(format!("invalid base64: {e}")))?;
        let dir = std::env::temp_dir().join("paintkiduakan");
        std::fs::create_dir_all(&dir).map_err(AppError::Io)?;
        let path = dir.join(format!("pkb-receipt-{sale_id}.pdf"));
        let mut f = std::fs::File::create(&path).map_err(AppError::Io)?;
        f.write_all(&bytes).map_err(AppError::Io)?;
        Ok(path.to_string_lossy().into_owned())
    }
}

/// Send raw byte data to a printer (ZPL, custom ESC/POS, etc.).
/// Reuses the same Win32 print pipeline as `cmd_print_receipt`.
#[tauri::command(rename_all = "snake_case")]
pub fn cmd_print_raw(
    state: tauri::State<'_, AppState>,
    printer_name: String,
    data: Vec<u8>,
) -> AppResult<()> {
    ipc_auth::authorize("cmd_print_raw", state.inner())?;
    validate_printer_name(&printer_name)?;
    if printer_name.trim().is_empty() {
        return Err(AppError::Validation("printer name is required".into()));
    }
    if data.is_empty() {
        return Err(AppError::Validation("print data must not be empty".into()));
    }
    if data.len() > 1024 * 1024 {
        return Err(AppError::Validation("print data exceeds 1 MB limit".into()));
    }
    log::info!(
        "cmd_print_raw: sending {} bytes to printer '{}'",
        data.len(),
        printer_name
    );
    print_raw(&printer_name, &data)
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, NaiveDateTime, TimeZone, Utc};
    fn parse_test_ts(s: &str) -> i64 {
        if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
            Utc.from_utc_datetime(&dt).timestamp_millis()
        } else if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
            Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
                .timestamp_millis()
        } else {
            0
        }
    }

    use super::*;

    #[test]
    fn title_case_preserves_short_acronyms_and_punctuation() {
        assert_eq!(
            to_title_case("  (ASIAN) PVC-paint usa  "),
            "(Asian) PVC-Paint Usa"
        );
    }

    #[test]
    fn receipt_starts_with_init_and_ends_with_cut() {
        let data = ReceiptData {
            shop_name: "Test Shop".into(),
            shop_address: None,
            shop_phone: None,
            shop_gstin: None,
            header: None,
            footer: None,
            terms: None,
            paper_size: Some("thermal-80mm".into()),
            sale_number: "INV-0001".into(),
            created_at: parse_test_ts("2026-06-23"),
            customer_name: None,
            items: vec![ReceiptItem {
                name: "Paint".into(),
                sku: None,
                qty: "1".into(),
                unit: "L".into(),
                unit_price: "Rs.100.00".into(),
                line_total: "Rs.100.00".into(),
                line_discount: None,
            }],
            subtotal: "Rs.100.00".into(),
            discount: "Rs.0.00".into(),
            total: "Rs.100.00".into(),
            refund_total: None,
            net_total: None,
            paid: "Rs.100.00".into(),
            due: "Rs.0.00".into(),
            payments: vec![ReceiptPayment {
                mode: "CASH".into(),
                amount: "Rs.100.00".into(),
            }],
        };
        let bytes = build_receipt(data);
        assert!(bytes.starts_with(&[ESC, b'@']));
        assert!(bytes.ends_with(&[GS, b'V', 0x42, 0x00]));
        assert!(bytes.contains(&LF));
    }

    #[test]
    fn empty_printer_name_is_rejected() {
        let data = ReceiptData {
            shop_name: "Test".into(),
            shop_address: None,
            shop_phone: None,
            shop_gstin: None,
            header: None,
            footer: None,
            terms: None,
            paper_size: None,
            sale_number: "1".into(),
            created_at: parse_test_ts(""),
            customer_name: None,
            items: vec![],
            subtotal: "".into(),
            discount: "".into(),
            total: "".into(),
            refund_total: None,
            net_total: None,
            paid: "".into(),
            due: "".into(),
            payments: vec![],
        };
        let err = validate_input("", &data).unwrap_err();
        assert!(matches!(err, AppError::Validation(_)));
    }

    fn minimal_receipt_data() -> ReceiptData {
        ReceiptData {
            shop_name: "Test Shop".into(),
            shop_address: None,
            shop_phone: None,
            shop_gstin: None,
            header: None,
            footer: None,
            terms: None,
            paper_size: Some("thermal-80mm".into()),
            sale_number: "INV-0001".into(),
            created_at: parse_test_ts("2026-06-23"),
            customer_name: None,
            items: vec![ReceiptItem {
                name: "Paint".into(),
                sku: None,
                qty: "1".into(),
                unit: "L".into(),
                unit_price: "Rs.100.00".into(),
                line_total: "Rs.100.00".into(),
                line_discount: None,
            }],
            subtotal: "Rs.100.00".into(),
            discount: "Rs.0.00".into(),
            total: "Rs.100.00".into(),
            refund_total: None,
            net_total: None,
            paid: "Rs.100.00".into(),
            due: "Rs.0.00".into(),
            payments: vec![ReceiptPayment {
                mode: "CASH".into(),
                amount: "Rs.100.00".into(),
            }],
        }
    }

    #[test]
    fn receipt_begins_with_init_and_codepage() {
        let data = minimal_receipt_data();
        let bytes = build_receipt(data);
        assert!(
            bytes.starts_with(&[ESC, b'@', ESC, b't', 0x00]),
            "receipt must start with init + codepage"
        );
    }

    #[test]
    fn legacy_receipt_payload_matches_original_bytes() {
        let data: ReceiptData = serde_json::from_value(serde_json::json!({
            "shop_name": "Shop", "paper_size": "thermal-58mm", "sale_number": "1",
            "created_at": 0, "items": [{
                "name": "Paint", "qty": "1", "unit": "L",
                "unit_price": "Rs.10.00", "line_total": "Rs.10.00"
            }], "subtotal": "Rs.10.00", "discount": "Rs.0.00",
            "total": "Rs.10.00", "paid": "Rs.10.00", "due": "Rs.0.00", "payments": []
        }))
        .unwrap();
        assert_eq!(data.refund_total, None);
        assert_eq!(data.net_total, None);
        let original = concat!(
            "\x1b@\x1bt\x00\x1ba\x01\x1b!\x08              Shop\n",
            "\x1b!\x00\x1ba\x00--------------------------------\n",
            "\x1b!\x08BILL: 1               1970-01-01\n",
            "\x1b!\x00--------------------------------\n",
            "\x1b!\x08ITEM\n",
            "\x1b!\x00Paint\n",
            " 1 L @ Rs.10.00         Rs.10.00\n",
            "--------------------------------\n",
            "Subtotal                Rs.10.00\n",
            "Discount                 Rs.0.00\n",
            "\x1b!\x08TOTAL                   Rs.10.00\n",
            "\x1b!\x00--------------------------------\n",
            "PAYMENTS\n",
            "Paid                    Rs.10.00\n",
            "Due                      Rs.0.00\n",
            "\x1bd\x03\x1dVB\x00",
        );
        assert_eq!(build_receipt(data), original.as_bytes());
    }

    #[test]
    fn measured_58mm_receipt_keeps_both_quantities_and_full_stored_rate() {
        let mut data = minimal_receipt_data();
        data.paper_size = Some("thermal-58mm".into());
        let item = &mut data.items[0];
        item.name = "Plywood".into();
        item.qty = "3".into();
        item.unit = "pc (96 sqft)".into();
        item.unit_price = "Rs.1.00499/Piece".into();
        item.line_total = "Rs.2.71".into();
        item.line_discount = Some("Rs.0.10".into());
        let bytes = build_receipt(data);
        let text = String::from_utf8(strip_esc(&bytes)).unwrap();
        assert!(text.lines().all(|line| line.len() <= WIDTH_58MM));
        let mut lines = text.lines().skip_while(|line| *line != "Plywood");
        assert_eq!(lines.next(), Some("Plywood"));
        assert_eq!(lines.next(), Some(" 3 pc (96 sqft)          Rs.2.71"));
        assert_eq!(lines.next(), Some(" @ Rs.1.00499/Piece"));
        assert!(lines.next().unwrap().trim_start().starts_with("discount"));
    }

    #[test]
    fn long_measured_detail_wraps_without_losing_quantity_or_rate() {
        let mut data = minimal_receipt_data();
        data.paper_size = Some("thermal-58mm".into());
        let item = &mut data.items[0];
        item.qty = "1234567.89".into();
        item.unit = "Large Sell Unit (12345678.9 sqft)".into();
        item.unit_price = "Rs.1234.56789/Large Sell Unit for Import".into();
        item.line_total = "Rs.12,34,567.89".into();
        let bytes = build_receipt(data);
        let text = String::from_utf8(strip_esc(&bytes)).unwrap();
        assert!(text.lines().all(|line| line.len() <= WIDTH_58MM));
        let mut lines = text.lines().skip_while(|line| *line != "Paint").skip(1);
        assert_eq!(
            lines.by_ref().take(2).collect::<String>(),
            " 1234567.89 Large Sell Unit (12345678.9 sqft)"
        );
        assert_eq!(lines.next().unwrap().trim(), "Rs.12,34,567.89");
        assert_eq!(
            lines.take(2).collect::<String>(),
            " @ Rs.1234.56789/Large Sell Unit for Import"
        );
    }

    #[test]
    fn refund_and_net_follow_total_only_when_present() {
        for (refund, net) in [
            (Some("Rs.25.00"), Some("Rs.75.00")),
            (None, Some("Rs.75.00")),
            (Some("Rs.25.00"), None),
        ] {
            let mut data = minimal_receipt_data();
            data.refund_total = refund.map(str::to_owned);
            data.net_total = net.map(str::to_owned);
            let bytes = build_receipt(data);
            let lines = String::from_utf8(strip_esc(&bytes)).unwrap();
            let mut lines = lines.lines().skip_while(|line| !line.starts_with("TOTAL"));
            assert!(lines.next().unwrap().ends_with("Rs.100.00"));
            for (label, value) in [("Refunds", refund), ("Net total", net)] {
                if let Some(value) = value {
                    let line = lines.next().unwrap();
                    assert!(line.starts_with(label), "{line:?}");
                    assert!(line.ends_with(value), "{line:?}");
                }
            }
            assert_eq!(
                lines.next(),
                Some("------------------------------------------------")
            );
        }
    }

    #[test]
    fn print_raw_validates_non_empty_printer() {
        let result = print_raw("", b"test");
        assert!(result.is_err());
    }

    #[test]
    fn validate_printer_name_rejects_empty() {
        assert!(validate_printer_name("").is_err());
    }

    #[test]
    fn validate_printer_name_rejects_path_traversal() {
        assert!(validate_printer_name("../etc/passwd").is_err());
        assert!(validate_printer_name("C:\\Windows\\System32").is_err());
        assert!(validate_printer_name("//server/share").is_err());
        assert!(validate_printer_name("name\0injection").is_err());
    }

    #[test]
    fn validate_printer_name_accepts_valid() {
        assert!(validate_printer_name("XP-80").is_ok());
        assert!(validate_printer_name("HP LaserJet Pro").is_ok());
        assert!(validate_printer_name("TSC_TE210").is_ok());
    }

    #[test]
    fn validate_printer_name_accepts_the_punctuation_windows_produces() {
        assert!(validate_printer_name("Xprinter XP-80C (Copy 1)").is_ok());
        assert!(validate_printer_name("EPSON TM-T82 Receipt(Network)").is_ok());
        assert!(validate_printer_name("Brother HL-L2350DW #2").is_ok());
        assert!(validate_printer_name("Canon G&G, Ltd's").is_ok());
        // Still no share paths, and no name that discovery used to mask.
        assert!(validate_printer_name("***\\***").is_err());
    }

    /// ESC/POS commands and the LF-separated printable text share one buffer;
    /// drop the control sequences so a line's column count can be measured.
    fn strip_esc(line: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < line.len() {
            match line[i] {
                ESC => i += if line.get(i + 1) == Some(&b'@') { 2 } else { 3 },
                GS => i += 4, // GS V m n
                b => {
                    out.push(b);
                    i += 1;
                }
            }
        }
        out
    }

    #[test]
    fn non_ascii_text_is_folded_so_columns_stay_honest() {
        let mut data = minimal_receipt_data();
        data.paper_size = Some("thermal-58mm".into());
        data.shop_name = "श्री पेंट्स".into();
        data.items[0].name = "Asian Paints Royale – Ultra".into();
        let bytes = build_receipt(data);

        // A CP437 head cannot render UTF-8, so nothing above ASCII may be sent.
        assert!(
            bytes.iter().all(|b| *b < 0x80),
            "receipt must be pure ASCII under ESC t 0"
        );

        for line in bytes.split(|b| *b == LF) {
            let printable = strip_esc(line);
            assert!(
                printable.len() <= WIDTH_58MM,
                "line {:?} is {} columns, over {WIDTH_58MM}",
                String::from_utf8_lossy(&printable),
                printable.len()
            );
        }
    }

    #[test]
    fn validate_printer_name_rejects_too_long() {
        let long_name = "A".repeat(65);
        assert!(validate_printer_name(&long_name).is_err());
        let ok_name = "A".repeat(64);
        assert!(validate_printer_name(&ok_name).is_ok());
    }
}
