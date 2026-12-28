const FONT_NOTO_SANS: &[u8] = include_bytes!("../fonts/NotoSans.ttf");
const FONT_NOTO_SERIF: &[u8] = include_bytes!("../fonts/NotoSerif.ttf");
const FONT_DEJAVU_SANS: &[u8] = include_bytes!("../fonts/DejaVuSans.ttf");
const FONT_DEJAVU_SERIF: &[u8] = include_bytes!("../fonts/DejaVuSerif.ttf");
const FONT_LIB_SANS: &[u8] = include_bytes!("../fonts/LiberationSans.ttf");
const FONT_LIB_SERIF: &[u8] = include_bytes!("../fonts/LiberationSerif.ttf");

fn dohvati_bajtove_fonta(naziv: &str) -> &'static [u8] {
    match naziv {
        "NotoSerif" => FONT_NOTO_SERIF,
        "DejaVuSans" => FONT_DEJAVU_SANS,
        "DejaVuSerif" => FONT_DEJAVU_SERIF,
        "LiberationSans" => FONT_LIB_SANS,
        "LiberationSerif" => FONT_LIB_SERIF,
        _ => FONT_NOTO_SANS,
    }
}
fn dekodiraj_pdf_string(bytes: &[u8]) -> String {
    // 1. Provjera za UTF-16BE (standardni Unicode u modernim PDF-ovima i nakon Tesseract OCR-a)
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let u16_niz: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16_niz);
    }
    // 2. Provjera ako je 2-bajtni CID / UTF-16BE bez BOM oznake (svaki drugi bajt 0x04 za ćirilicu)
    if bytes.len() >= 2 && bytes.len() % 2 == 0 && bytes.iter().step_by(2).any(|&b| b == 0x04) {
        let u16_niz: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&u16_niz);
    }
    // 3. Windows-1251 (standardni 1-bajtni ćirilični encoding u starijim PDF-ovima)
    bytes.iter().map(|&b| match b {
        0x80 => 'Ђ', 0x81 => 'Ѓ', 0x83 => 'ѓ', 0x8A => 'Љ', 0x8C => 'Њ',
        0x8D => 'Ќ', 0x8E => 'Ћ', 0x8F => 'Џ', 0x90 => 'ђ', 0x9A => 'љ',
        0x9C => 'њ', 0x9D => 'ќ', 0x9E => 'ћ', 0x9F => 'џ', 0xA1 => 'Ў',
        0xA2 => 'ў', 0xA3 => 'Ј', 0xA5 => 'Ґ', 0xA8 => 'Ё', 0xAA => 'Є',
        0xAF => 'Ї', 0xB2 => 'І', 0xB3 => 'і', 0xB4 => 'ґ', 0xB8 => 'ё',
        0xBA => 'є', 0xBC => 'ј', 0xBD => 'Ѕ', 0xBE => 'ѕ', 0xBF => 'ї',
        0xC0..=0xDF => char::from_u32(0x0410 + (b - 0xC0) as u32).unwrap_or('?'),
        0xE0..=0xFF => char::from_u32(0x0430 + (b - 0xE0) as u32).unwrap_or('?'),
        _ => b as char,
    }).collect()
}

fn kodiraj_utf16be_s_bom(tekst: &str) -> Vec<u8> {
    let mut izlaz = vec![0xFE, 0xFF];
    for u in tekst.encode_utf16() {
        izlaz.extend_from_slice(&u.to_be_bytes());
    }
    izlaz
}
fn ugradi_unicode_font(doc: &mut Document, naziv_fonta: &str) -> ObjectId {
    let font_bytes = dohvati_bajtove_fonta(naziv_fonta);

    // 1. Stream sa samim .ttf fontom
    let mut font_stream_dict = lopdf::Dictionary::new();
    font_stream_dict.set("Length1", font_bytes.len() as i64);
    let font_file_id = doc.add_object(lopdf::Stream::new(font_stream_dict, font_bytes.to_vec()));

    // 2. FontDescriptor
    let mut desc = lopdf::Dictionary::new();
    desc.set("Type", "FontDescriptor");
    desc.set("FontName", naziv_fonta);
    desc.set("Flags", 32);
    desc.set("FontBBox", vec![(-1000).into(), (-300).into(), 2000.into(), 1200.into()]);
    desc.set("ItalicAngle", 0);
    desc.set("Ascent", 900);
    desc.set("Descent", -250);
    desc.set("CapHeight", 700);
    desc.set("StemV", 80);
    desc.set("FontFile2", font_file_id);
    let desc_id = doc.add_object(Object::Dictionary(desc));

    // 3. CIDFontType2
    let mut cid_info = lopdf::Dictionary::new();
    cid_info.set("Registry", Object::string_literal("Adobe"));
    cid_info.set("Ordering", Object::string_literal("Identity"));
    cid_info.set("Supplement", 0);

    let mut cid_font = lopdf::Dictionary::new();
    cid_font.set("Type", "Font");
    cid_font.set("Subtype", "CIDFontType2");
    cid_font.set("BaseFont", naziv_fonta);
    cid_font.set("CIDSystemInfo", Object::Dictionary(cid_info));
    cid_font.set("FontDescriptor", desc_id);
    cid_font.set("DW", 550);
    let cid_font_id = doc.add_object(Object::Dictionary(cid_font));

    // 4. Glavni Type0 Unicode font (Identity-H)
    let mut type0 = lopdf::Dictionary::new();
    type0.set("Type", "Font");
    type0.set("Subtype", "Type0");
    type0.set("BaseFont", naziv_fonta);
    type0.set("Encoding", "Identity-H");
    type0.set("DescendantFonts", vec![Object::Reference(cid_font_id)]);
    doc.add_object(Object::Dictionary(type0))
}
#[tauri::command]
fn preslovi_pdf_u_novi_pdf(
    ulazna_putanja: String,
    izlazna_putanja: String,
    jezik: String,
    odabrani_font: String,
) -> Result<String, String> {
    let mut doc = Document::load(&ulazna_putanja).map_err(|e| format!("Greška pri otvaranju: {}", e))?;
    let novi_font_id = ugradi_unicode_font(&mut doc, &odabrani_font);
    let stranice: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();

    for (_, page_id) in stranice {
        // Preusmjeri sve fontove na stranici na naš ugrađeni Unicode font (č, ć, ž, š, đ)
        if let Ok(page_dict) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
            if let Ok(res) = page_dict.get_mut(b"Resources").and_then(Object::as_dict_mut) {
                if let Ok(fonts) = res.get_mut(b"Font").and_then(Object::as_dict_mut) {
                    let kljucevi: Vec<Vec<u8>> = fonts.iter().map(|(k, _)| k.clone()).collect();
                    for k in kljucevi {
                        fonts.set(k, Object::Reference(novi_font_id));
                    }
                }
            }
        }

        // Obrada tekstualnih naredbi na stranici (slike i crteži ostaju netaknuti!)
        if let Ok(mut content) = doc.get_and_decode_page_content(page_id) {
            for op in &mut content.operations {
                if op.operator == "Tj" || op.operator == "'" || op.operator == "\"" {
                    if let Some(Object::String(bytes, fmt)) = op.operands.last_mut() {
                        let orig = dekodiraj_pdf_string(bytes);
                        let lat = preslovi_tekst(&orig, &jezik);
                        *bytes = kodiraj_utf16be_s_bom(&lat);
                        *fmt = lopdf::StringFormat::Hexadecimal;
                    }
                } else if op.operator == "TJ" {
                    if let Some(Object::Array(arr)) = op.operands.first_mut() {
                        for item in arr.iter_mut() {
                            if let Object::String(bytes, fmt) = item {
                                let orig = dekodiraj_pdf_string(bytes);
                                let lat = preslovi_tekst(&orig, &jezik);
                                *bytes = kodiraj_utf16be_s_bom(&lat);
                                *fmt = lopdf::StringFormat::Hexadecimal;
                            }
                        }
                    }
                }
            }
            if let Ok(novi_sadrzaj) = content.encode() {
                let _ = doc.change_page_content(page_id, novi_sadrzaj);
            }
        }
    }

    doc.compress();
    doc.save(&izlazna_putanja).map_err(|e| format!("Greška pri spremanju: {}", e))?;
    Ok("Novi latinični PDF je uspješno izrađen i spremljen!".into())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            dohvati_broj_stranica,
            spoji_pdfove,
            uredi_stranice_pdfa,
            pokreni_ocr,
            preslovi_pdf_u_novi_pdf
        ])
        .run(tauri::generate_context!())
        .expect("Greška pri pokretanju aplikacije");
}
