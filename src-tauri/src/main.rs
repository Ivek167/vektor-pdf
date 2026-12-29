#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use lopdf::{dictionary, Document, Encoding, Object, ObjectId};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn dohvati_bajtove_fonta(naziv: &str) -> Vec<u8> {
    let tip = naziv.to_lowercase();
    let kandidati: &[&str] = if tip.contains("serif") || tip.contains("times") {
        &[
            "C:\\Windows\\Fonts\\times.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSerif-Regular.ttf",
        ]
    } else if tip.contains("mono") || tip.contains("courier") {
        &[
            "C:\\Windows\\Fonts\\cour.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        ]
    } else {
        &[
            "C:\\Windows\\Fonts\\arial.ttf",
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        ]
    };

    for p in kandidati {
        if let Ok(bytes) = fs::read(p) {
            return bytes;
        }
    }
    Vec::new()
}

fn dohvati_tessdata_putanju() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p1 = dir.join("tesseract-ocr").join("tessdata");
            if p1.exists() {
                return p1;
            }
            let p2 = dir.join("tessdata");
            if p2.exists() {
                return p2;
            }
        }
    }
    PathBuf::from("tesseract-ocr").join("tessdata")
}

fn dohvati_tesseract_bin() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let win = dir.join("tesseract-ocr").join("tesseract.exe");
            if win.exists() {
                return win;
            }
            let lin = dir.join("tesseract-ocr").join("tesseract");
            if lin.exists() {
                return lin;
            }
        }
    }
    PathBuf::from("tesseract")
}

#[tauri::command]
fn dohvati_broj_stranica(putanja: String) -> Result<usize, String> {
    let doc = Document::load(&putanja).map_err(|e| format!("Greška pri otvaranju: {}", e))?;
    Ok(doc.get_pages().len())
}

#[tauri::command]
fn spoji_pdfove(ulazne_putanje: Vec<String>, izlazna_putanja: String) -> Result<String, String> {
    if ulazne_putanje.is_empty() {
        return Err("Odaberite barem jedan PDF.".into());
    }
    let mut max_id = 1;
    let mut pagenum = 1;
    let mut documents_pages = BTreeMap::new();
    let mut documents_objects = BTreeMap::new();

    for path in ulazne_putanje {
        let mut doc = Document::load(&path).map_err(|e| format!("Greška ({}): {}", path, e))?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;
        for (_, object_id) in doc.get_pages() {
            if let Ok(obj) = doc.get_object(object_id) {
                documents_pages.insert(pagenum, (object_id, obj.clone()));
                pagenum += 1;
            }
        }
        documents_objects.extend(doc.objects);
    }

    let mut final_doc = Document::with_version("1.5");
    final_doc.objects = documents_objects;
    let pages_id = final_doc.new_object_id();
    let mut kids = Vec::new();

    for (_, (object_id, object)) in documents_pages {
        if let Ok(mut dict) = object.as_dict().cloned() {
            dict.set("Parent", pages_id);
            final_doc.objects.insert(object_id, Object::Dictionary(dict));
            kids.push(Object::Reference(object_id));
        }
    }

    let mut pages_dict = lopdf::Dictionary::new();
    pages_dict.set("Type", "Pages");
    pages_dict.set("Kids", kids);
    pages_dict.set("Count", (pagenum - 1) as i64);
    final_doc.objects.insert(pages_id, Object::Dictionary(pages_dict));

    let catalog_id = final_doc.add_object(lopdf::dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    final_doc.trailer.set("Root", catalog_id);
    final_doc.compress();
    final_doc.save(&izlazna_putanja).map_err(|e| format!("Greška pri spremanju: {}", e))?;
    Ok("PDF datoteke su uspješno spojene!".into())
}

#[tauri::command]
fn uredi_stranice_pdfa(ulazna_putanja: String, izlazna_putanja: String, odabrane_stranice: Vec<u32>) -> Result<String, String> {
    if odabrane_stranice.is_empty() {
        return Err("Niste odabrali nijednu stranicu.".into());
    }
    let mut doc = Document::load(&ulazna_putanja).map_err(|e| format!("Greška pri otvaranju: {}", e))?;
    let sve_stranice = doc.get_pages();
    let mut novi_kids = Vec::new();
    let mut zadrzani_idovi = Vec::new();

    for br in &odabrane_stranice {
        if let Some(&page_id) = sve_stranice.get(br) {
            novi_kids.push(Object::Reference(page_id));
            zadrzani_idovi.push(page_id);
        }
    }

    if novi_kids.is_empty() {
        return Err("Odabrane stranice ne postoje u dokumentu.".into());
    }

    let catalog = doc.catalog().map_err(|e| format!("Greška kataloga: {}", e))?;
    let pages_id = catalog.get(b"Pages").and_then(Object::as_reference)
        .map_err(|e| format!("Greška Pages objekta: {}", e))?;

    if let Ok(pages_dict) = doc.get_object_mut(pages_id).and_then(Object::as_dict_mut) {
        pages_dict.set("Kids", novi_kids);
        pages_dict.set("Count", zadrzani_idovi.len() as i64);
    }

    doc.prune_objects();
    doc.compress();
    doc.save(&izlazna_putanja).map_err(|e| format!("Greška pri spremanju: {}", e))?;
    Ok("Stranice su uspješno uređene i spremljene!".into())
}

#[tauri::command]
fn dohvati_dostupne_ocr_jezike() -> Vec<String> {
    let mut jezici = Vec::new();
    let putanja = dohvati_tessdata_putanju();
    if let Ok(entries) = fs::read_dir(&putanja) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("traineddata") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if stem != "osd" {
                        jezici.push(stem.to_string());
                    }
                }
            }
        }
    }
    jezici.sort();
    jezici
}

#[tauri::command]
fn otvori_tessdata_mapu() -> Result<String, String> {
    let putanja = dohvati_tessdata_putanju();
    fs::create_dir_all(&putanja).map_err(|e| format!("Greška mape: {}", e))?;
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(&putanja).spawn();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(&putanja).spawn();
    Ok(putanja.to_string_lossy().into_owned())
}

#[tauri::command]
fn uvezi_ocr_jezik(izvorna_putanja: String) -> Result<String, String> {
    let src = PathBuf::from(&izvorna_putanja);
    let ime = src.file_name().ok_or("Neispravan naziv datoteke.")?;
    let cilj_mapa = dohvati_tessdata_putanju();
    fs::create_dir_all(&cilj_mapa).map_err(|e| format!("Greška mape: {}", e))?;
    fs::copy(&src, cilj_mapa.join(ime)).map_err(|e| format!("Greška kopiranja: {}", e))?;
    Ok("Jezik za OCR je uspješno uvezen!".into())
}

#[tauri::command]
fn pokreni_ocr(ulazna_putanja: String, jezik: String) -> Result<String, String> {
    let tesseract_bin = dohvati_tesseract_bin();
    let tessdata_dir = dohvati_tessdata_putanju();
    let mut cmd = Command::new(&tesseract_bin);
    cmd.arg(&ulazna_putanja).arg("stdout").arg("-l").arg(&jezik);
    if tessdata_dir.exists() {
        cmd.arg("--tessdata-dir").arg(&tessdata_dir);
    }
    let output = cmd.output().map_err(|e| format!("Tesseract greška: {}", e))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn preslovi_tekst(tekst: &str, jezik: &str) -> String {
    let mut izlaz = String::with_capacity(tekst.len());
    for ch in tekst.chars() {
        let zamjena = match (jezik, ch) {
            (_, 'А') => "A", (_, 'а') => "a",
            (_, 'Б') => "B", (_, 'б') => "b",
            (_, 'В') => "V", (_, 'в') => "v",
            (_, 'Г') => "G", (_, 'г') => "g",
            (_, 'Д') => "D", (_, 'д') => "d",
            (_, 'Е') => "E", (_, 'е') => "e",
            (_, 'Ж') => "Ž", (_, 'ж') => "ž",
            (_, 'З') => "Z", (_, 'з') => "z",
            (_, 'И') => "I", (_, 'и') => "i",
            (_, 'Й') => "J", (_, 'й') => "j",
            (_, 'К') => "K", (_, 'к') => "k",
            (_, 'Л') => "L", (_, 'л') => "l",
            (_, 'М') => "M", (_, 'м') => "m",
            (_, 'Н') => "N", (_, 'н') => "n",
            (_, 'О') => "O", (_, 'о') => "o",
            (_, 'П') => "P", (_, 'п') => "p",
            (_, 'Р') => "R", (_, 'р') => "r",
            (_, 'С') => "S", (_, 'с') => "s",
            (_, 'Т') => "T", (_, 'т') => "t",
            (_, 'У') => "U", (_, 'у') => "u",
            (_, 'Ф') => "F", (_, 'ф') => "f",
            (_, 'Х') => "H", (_, 'х') => "h",
            (_, 'Ц') => "C", (_, 'ц') => "c",
            (_, 'Ч') => "Č", (_, 'ч') => "č",
            (_, 'Ш') => "Š", (_, 'ш') => "š",
            (_, 'Ђ') => "Đ", (_, 'ђ') => "đ",
            (_, 'Ј') => "J", (_, 'ј') => "j",
            (_, 'Љ') => "Lj", (_, 'љ') => "lj",
            (_, 'Њ') => "Nj", (_, 'њ') => "nj",
            (_, 'Ћ') => "Ć", (_, 'ћ') => "ć",
            (_, 'Џ') => "Dž", (_, 'џ') => "dž",
            (_, 'Ѓ') => "Gj", (_, 'ѓ') => "gj",
            (_, 'Ѕ') => "Dz", (_, 'ѕ') => "dz",
            (_, 'Ќ') => "Kj", (_, 'ќ') => "kj",
            ("bg", 'Щ') => "Št", ("bg", 'щ') => "št",
            (_, 'Щ') => "Šč", (_, 'щ') => "šč",
            ("bg", 'Ъ') => "Ă", ("bg", 'ъ') => "ă",
            (_, 'Ъ') | (_, 'ъ') | (_, 'Ь') | (_, 'ь') => "",
            (_, 'Ы') => "Y", (_, 'ы') => "y",
            (_, 'Э') => "E", (_, 'э') => "e",
            (_, 'Ю') => "Ju", (_, 'ю') => "ju",
            (_, 'Я') => "Ja", (_, 'я') => "ja",
            (_, 'Є') => "Je", (_, 'є') => "je",
            (_, 'І') => "I", (_, 'і') => "i",
            (_, 'Ї') => "Ji", (_, 'ї') => "ji",
            (_, 'Ґ') => "G", (_, 'ґ') => "g",
            _ => {
                izlaz.push(ch);
                continue;
            }
        };
        izlaz.push_str(zamjena);
    }
    izlaz
}

fn tekst_u_gid_bajtove(tekst: &str, font_bytes: &[u8]) -> Vec<u8> {
    let mut izlaz = Vec::with_capacity(tekst.len() * 2);
    if let Ok(face) = ttf_parser::Face::parse(font_bytes, 0) {
        for ch in tekst.chars() {
            let gid = face.glyph_index(ch).map(|g| g.0).unwrap_or(0);
            izlaz.extend_from_slice(&gid.to_be_bytes());
        }
    }
    izlaz
}

fn ucitaj_tounicode_tablicu(doc: &Document, font_dict: &lopdf::Dictionary) -> HashMap<u16, String> {
    let mut mapa = HashMap::new();
    let mut stream_id_opt = font_dict.get(b"ToUnicode").ok().and_then(|o| o.as_reference().ok());

    if stream_id_opt.is_none() {
        if let Ok(Object::Array(desc)) = font_dict.get(b"DescendantFonts") {
            if let Some(Object::Reference(cid_id)) = desc.first() {
                if let Ok(cid_dict) = doc.get_object(*cid_id).and_then(Object::as_dict) {
                    stream_id_opt = cid_dict.get(b"ToUnicode").ok().and_then(|o| o.as_reference().ok());
                }
            }
        }
    }

    let Some(stream_id) = stream_id_opt else { return mapa; };
    let Ok(stream) = doc.get_object(stream_id).and_then(Object::as_stream) else { return mapa; };
    let raw = stream.decompressed_content().unwrap_or_else(|_| stream.content.clone());
    let tekst = String::from_utf8_lossy(&raw);

    let hex_u_u16 = |s: &str| -> Option<u16> {
        let c = s.trim().trim_start_matches('<').trim_end_matches('>');
        u16::from_str_radix(c, 16).ok()
    };
    let hex_u_tekst = |s: &str| -> String {
        let c = s.trim().trim_start_matches('<').trim_end_matches('>');
        let b: Vec<u8> = (0..c.len()).step_by(2)
            .filter_map(|i| c.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
            .collect();
        if b.len() >= 2 && b.len() % 2 == 0 {
            let u16s: Vec<u16> = b.chunks_exact(2).map(|w| u16::from_be_bytes([w[0], w[1]])).collect();
            String::from_utf16_lossy(&u16s)
        } else {
            String::from_utf8_lossy(&b).into_owned()
        }
    };

    for dio in tekst.split("beginbfchar").skip(1) {
        if let Some(blok) = dio.split("endbfchar").next() {
            let tok: Vec<&str> = blok.split_whitespace().collect();
            for par in tok.chunks_exact(2) {
                if let Some(k) = hex_u_u16(par[0]) {
                    mapa.insert(k, hex_u_tekst(par[1]));
                }
            }
        }
    }

    for dio in tekst.split("beginbfrange").skip(1) {
        if let Some(blok) = dio.split("endbfrange").next() {
            let tok: Vec<&str> = blok.split_whitespace().collect();
            let mut i = 0;
            while i + 2 < tok.len() {
                if let (Some(start), Some(end)) = (hex_u_u16(tok[i]), hex_u_u16(tok[i + 1])) {
                    if tok[i + 2].starts_with('[') {
                        let mut niz = String::new();
                        let mut j = i + 2;
                        while j < tok.len() {
                            niz.push_str(tok[j]);
                            niz.push(' ');
                            if tok[j].contains(']') { break; }
                            j += 1;
                        }
                        let unutra = niz.trim().trim_start_matches('[').trim_end_matches(']');
                        for (idx, stavka) in unutra.split_whitespace().enumerate() {
                            if let Some(k) = start.checked_add(idx as u16) {
                                if k <= end { mapa.insert(k, hex_u_tekst(stavka)); }
                            }
                        }
                        i = j + 1;
                        continue;
                    } else {
                        let prvi_tekst = hex_u_tekst(tok[i + 2]);
                        if let Some(prvi_char) = prvi_tekst.chars().next() {
                            let baza = prvi_char as u32;
                            for offset in 0..=(end.saturating_sub(start)) {
                                if let Some(ch) = char::from_u32(baza + offset as u32) {
                                    mapa.insert(start + offset, ch.to_string());
                                }
                            }
                        }
                    }
                }
                i += 3;
            }
        }
    }
    mapa
}

fn dekodiraj_pdf_bajtove(
    tounicode: Option<&HashMap<u16, String>>,
    enc: Option<&Encoding>,
    bytes: &[u8],
) -> String {
    if let Some(mapa) = tounicode {
        if !mapa.is_empty() {
            let mut out = String::new();
            let mut pronadjeno = false;
            if bytes.len() >= 2 && bytes.len() % 2 == 0 {
                for c in bytes.chunks_exact(2) {
                    let k = u16::from_be_bytes([c[0], c[1]]);
                    if let Some(s) = mapa.get(&k) {
                        out.push_str(s);
                        pronadjeno = true;
                    }
                }
                if pronadjeno { return out; }
            }
            out.clear();
            for &b in bytes {
                if let Some(s) = mapa.get(&(b as u16)) {
                    out.push_str(s);
                    pronadjeno = true;
                } else {
                    out.push(b as char);
                }
            }
            if pronadjeno { return out; }
        }
    }
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 2 {
        let u16s: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&u16s);
    }
    if let Some(e) = enc {
        if let Ok(txt) = Document::decode_text(e, bytes) {
            if !txt.contains('\u{FFFD}') && !txt.is_empty() { return txt; }
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn ugradi_unicode_font(doc: &mut Document, naziv_fonta: &str) -> (ObjectId, Vec<u8>) {
    let font_bytes = dohvati_bajtove_fonta(naziv_fonta);
    let mut f_dict = lopdf::Dictionary::new();
    f_dict.set("Length1", font_bytes.len() as i64);
    let font_file_id = doc.add_object(lopdf::Stream::new(f_dict, font_bytes.to_vec()));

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

    let mut sirine_w: Vec<Object> = Vec::new();
    let mut parovi = Vec::new();
    if let Ok(face) = ttf_parser::Face::parse(&font_bytes, 0) {
        let upem = face.units_per_em() as f32;
        for code in 0x0020u32..=0x0250u32 {
            if let Some(ch) = char::from_u32(code) {
                if let Some(gid) = face.glyph_index(ch) {
                    parovi.push(format!("<{:04X}> <{:04X}>", gid.0, code));
                    if let Some(adv) = face.glyph_hor_advance(gid) {
                        let w = ((adv as f32 / upem) * 1000.0).round() as i64;
                        sirine_w.push((gid.0 as i64).into());
                        sirine_w.push(vec![w.into()].into());
                    }
                }
            }
        }
    }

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
    cid_font.set("CIDToGIDMap", "Identity");
    cid_font.set("DW", 500);
    if !sirine_w.is_empty() {
        cid_font.set("W", sirine_w);
    }
    let cid_font_id = doc.add_object(Object::Dictionary(cid_font));

    let mut cmap = String::from("/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def /CMapType 2 def\n1 begincodespacerange <0000> <FFFF> endcodespacerange\n");
    for chunk in parovi.chunks(100) {
        cmap.push_str(&format!("{} beginbfchar\n{}\nendbfchar\n", chunk.len(), chunk.join("\n")));
    }
    cmap.push_str("endcmap CMapName currentdict /CMap defineresource pop end end");
    let to_unicode_id = doc.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), cmap.into_bytes()));

    let mut type0 = lopdf::Dictionary::new();
    type0.set("Type", "Font");
    type0.set("Subtype", "Type0");
    type0.set("BaseFont", naziv_fonta);
    type0.set("Encoding", "Identity-H");
    type0.set("DescendantFonts", vec![Object::Reference(cid_font_id)]);
    type0.set("ToUnicode", to_unicode_id);
    (doc.add_object(Object::Dictionary(type0)), font_bytes.to_vec())
}

#[tauri::command]
fn preslovi_pdf_u_novi_pdf(ulazna_putanja: String, izlazna_putanja: String, jezik: String, odabrani_font: String) -> Result<String, String> {
    let mut doc = Document::load(&ulazna_putanja).map_err(|e| format!("Greška pri otvaranju: {}", e))?;
    let (novi_font_id, font_bytes) = ugradi_unicode_font(&mut doc, &odabrani_font);
    let stranice: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();

    for (_, page_id) in stranice {
        let mut novi_sadrzaj_za_spremanje = None;
        let mut lista_font_idova = Vec::new();

        if let Ok(fonts) = doc.get_page_fonts(page_id) {
            let mut font_encodings: HashMap<Vec<u8>, Encoding> = HashMap::new();
            let mut font_tounicode: HashMap<Vec<u8>, HashMap<u16, String>> = HashMap::new();
            for (ime, font_dict) in &fonts {
                if let Ok(enc) = font_dict.get_font_encoding(&doc) {
                    font_encodings.insert(ime.clone(), enc);
                }
                let tu = ucitaj_tounicode_tablicu(&doc, font_dict);
                if !tu.is_empty() {
                    font_tounicode.insert(ime.clone(), tu);
                }
                lista_font_idova.push(ime.clone());
            }

            if let Ok(mut content) = doc.get_and_decode_page_content(page_id) {
                let mut aktivni_enc: Option<&Encoding> = None;
                let mut aktivni_tu: Option<&HashMap<u16, String>> = None;
                for op in &mut content.operations {
                    if op.operator == "Tf" {
                        if let Some(Object::Name(ime)) = op.operands.first() {
                            aktivni_enc = font_encodings.get(ime);
                            aktivni_tu = font_tounicode.get(ime);
                        }
                    } else if op.operator == "Tj" || op.operator == "'" || op.operator == "\"" {
                        if let Some(Object::String(bytes, fmt)) = op.operands.last_mut() {
                            let orig = dekodiraj_pdf_bajtove(aktivni_tu, aktivni_enc, bytes);
                            let lat = preslovi_tekst(&orig, &jezik);
                            *bytes = tekst_u_gid_bajtove(&lat, &font_bytes);
                            *fmt = lopdf::StringFormat::Hexadecimal;
                        }
                    } else if op.operator == "TJ" {
                        if let Some(Object::Array(arr)) = op.operands.first_mut() {
                            for item in arr.iter_mut() {
                                if let Object::String(bytes, fmt) = item {
                                    let orig = dekodiraj_pdf_bajtove(aktivni_tu, aktivni_enc, bytes);
                                    let lat = preslovi_tekst(&orig, &jezik);
                                    *bytes = tekst_u_gid_bajtove(&lat, &font_bytes);
                                    *fmt = lopdf::StringFormat::Hexadecimal;
                                }
                            }
                        }
                    }
                }
                if let Ok(encoded) = content.encode() {
                    novi_sadrzaj_za_spremanje = Some(encoded);
                }
            }
        }

        if let Ok(page_dict) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
            if let Ok(res) = page_dict.get_mut(b"Resources").and_then(Object::as_dict_mut) {
                if let Ok(fonts) = res.get_mut(b"Font").and_then(Object::as_dict_mut) {
                    for k in &lista_font_idova {
                        fonts.set(k.clone(), Object::Reference(novi_font_id));
                    }
                }
            }
        }
        if let Some(novi_sadrzaj) = novi_sadrzaj_za_spremanje {
            let _ = doc.change_page_content(page_id, novi_sadrzaj);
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
            dohvati_broj_stranica, spoji_pdfove, uredi_stranice_pdfa,
            pokreni_ocr, dohvati_dostupne_ocr_jezike, otvori_tessdata_mapu,
            uvezi_ocr_jezik, preslovi_pdf_u_novi_pdf
        ])
        .run(tauri::generate_context!())
        .expect("Greška pri pokretanju aplikacije");
}
