#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use lopdf::{Document, Object, ObjectId};
use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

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

#[tauri::command]
fn dohvati_broj_stranica(putanja: String) -> Result<usize, String> {
    let doc = Document::load(&putanja).map_err(|e| format!("Greška: {}", e))?;
    Ok(doc.get_pages().len())
}

#[tauri::command]
fn spoji_pdfove(ulazne_putanje: Vec<String>, izlazna_putanja: String) -> Result<String, String> {
    if ulazne_putanje.len() < 2 {
        return Err("Odaberite barem dva PDF dokumenta.".into());
    }
    let mut max_id = 1;
    let mut pagenum = 1;
    let mut documents_pages = BTreeMap::new();
    let mut documents_objects = BTreeMap::new();

    for path in ulazne_putanje {
        let mut doc = Document::load(&path).map_err(|e| format!("Greška: {}", e))?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;
        for (_, object_id) in doc.get_pages() {
            let old_object = doc.get_object(object_id).map_err(|e| e.to_string())?.clone();
            documents_pages.insert((pagenum, object_id), old_object);
            pagenum += 1;
        }
        documents_objects.extend(doc.objects);
    }
    let mut novi_doc = Document::with_version("1.5");
    let pages_id = novi_doc.new_object_id();
    let mut pages_kids = Vec::new();

    for ((_, object_id), object) in documents_pages {
        novi_doc.objects.insert(object_id, object);
        if let Ok(dict) = novi_doc.get_object_mut(object_id).and_then(Object::as_dict_mut) {
            dict.set("Parent", pages_id);
        }
        pages_kids.push(Object::Reference(object_id));
    }
    novi_doc.objects.extend(documents_objects);
    let mut pages_dict = lopdf::Dictionary::new();
    pages_dict.set("Type", "Pages");
    pages_dict.set("Kids", pages_kids);
    pages_dict.set("Count", (pagenum - 1) as i64);
    novi_doc.objects.insert(pages_id, Object::Dictionary(pages_dict));

    let catalog_id = novi_doc.new_object_id();
    let mut catalog_dict = lopdf::Dictionary::new();
    catalog_dict.set("Type", "Catalog");
    catalog_dict.set("Pages", pages_id);
    novi_doc.objects.insert(catalog_id, Object::Dictionary(catalog_dict));

    novi_doc.trailer.set("Root", catalog_id);
    novi_doc.compress();
    novi_doc.save(&izlazna_putanja).map_err(|e| format!("Greška pri spremanju: {}", e))?;
    Ok("PDF dokumenti su uspješno spojeni!".into())
}

#[tauri::command]
fn uredi_stranice_pdfa(ulazna_putanja: String, izlazna_putanja: String, novi_redoslijed: Vec<u32>) -> Result<String, String> {
    if novi_redoslijed.is_empty() { return Err("Niste odabrali nijednu stranicu.".into()); }
    let mut doc = Document::load(&ulazna_putanja).map_err(|e| format!("Greška: {}", e))?;
    let postojece_stranice = doc.get_pages();
    let ukupno = postojece_stranice.len() as u32;

    let mut odabrani_idovi: Vec<ObjectId> = Vec::new();
    for &br_str in &novi_redoslijed {
        if br_str == 0 || br_str > ukupno { return Err(format!("Stranica {} ne postoji.", br_str)); }
        if let Some(&obj_id) = postojece_stranice.get(&br_str) {
            let novi_id = doc.add_object(doc.get_object(obj_id).map_err(|e| e.to_string())?.clone());
            odabrani_idovi.push(novi_id);
        }
    }
    let catalog = doc.catalog().map_err(|e| e.to_string())?;
    let pages_id = catalog.get(b"Pages").and_then(Object::as_reference).map_err(|e| e.to_string())?;
    let kids: Vec<Object> = odabrani_idovi.iter().map(|&id| {
        if let Ok(dict) = doc.get_object_mut(id).and_then(Object::as_dict_mut) { dict.set("Parent", pages_id); }
        Object::Reference(id)
    }).collect();
    if let Ok(pages_dict) = doc.get_object_mut(pages_id).and_then(Object::as_dict_mut) {
        pages_dict.set("Kids", kids);
        pages_dict.set("Count", odabrani_idovi.len() as i64);
    }
    doc.prune_objects();
    doc.compress();
    doc.save(&izlazna_putanja).map_err(|e| format!("Greška pri spremanju: {}", e))?;
    Ok("Stranice su uspješno obrađene!".into())
}
fn pronadji_tesseract() -> Result<(PathBuf, Option<PathBuf>), String> {
    let baza_mapa = if let Ok(appimage) = env::var("APPIMAGE") {
        PathBuf::from(appimage).parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
    } else if let Ok(exe) = env::current_exe() {
        exe.parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
    } else {
        PathBuf::from(".")
    };

    let lokalni_folder = if baza_mapa.join("Tesseract-OCR").exists() {
        baza_mapa.join("Tesseract-OCR")
    } else {
        baza_mapa.join("tesseract-ocr")
    };
    let lokalni_tessdata = lokalni_folder.join("tessdata");

    #[cfg(target_os = "windows")]
    {
        let lokalni_exe = lokalni_folder.join("tesseract.exe");
        if lokalni_exe.exists() {
            let td = if lokalni_tessdata.exists() { Some(lokalni_tessdata) } else { None };
            return Ok((lokalni_exe, td));
        }
        return Err("Mapa 'tesseract-ocr' (ili 'Tesseract-OCR') nije pronađena pored aplikacije.".into());
    }

    #[cfg(target_os = "linux")]
    {
        let lokalni_bin = lokalni_folder.join("tesseract");
        let bin = if lokalni_bin.exists() {
            lokalni_bin
        } else if Command::new("tesseract").arg("--version").output().is_ok() {
            PathBuf::from("tesseract")
        } else {
            return Err("Tesseract nije pronađen ni lokalno ni u sustavu.".into());
        };
        let td = if lokalni_tessdata.exists() { Some(lokalni_tessdata) } else { None };
        return Ok((bin, td));
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    Err("Nepodržan OS.".into())
}

#[tauri::command]
fn dohvati_dostupne_ocr_jezike() -> Vec<String> {
    let mut jezici = Vec::new();
    let mut putanje = Vec::new();
    if let Ok((_, Some(td))) = pronadji_tesseract() { putanje.push(td); }
    #[cfg(target_os = "linux")]
    {
        putanje.push(PathBuf::from("/usr/share/tesseract-ocr/5/tessdata"));
        putanje.push(PathBuf::from("/usr/share/tesseract-ocr/4.00/tessdata"));
        putanje.push(PathBuf::from("/usr/share/tessdata"));
    }
    for dir in putanje {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|s| s.to_str()) == Some("traineddata") {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        if stem != "osd" && !jezici.contains(&stem.to_string()) {
                            jezici.push(stem.to_string());
                        }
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
    let baza = if let Ok(appimage) = env::var("APPIMAGE") {
        PathBuf::from(appimage).parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
    } else if let Ok(exe) = env::current_exe() {
        exe.parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
    } else {
        PathBuf::from(".")
    };
    let folder = if baza.join("Tesseract-OCR").exists() { baza.join("Tesseract-OCR") } else { baza.join("tesseract-ocr") };
    let td = folder.join("tessdata");
    std::fs::create_dir_all(&td).map_err(|e| format!("Greška pri stvaranju mape: {}", e))?;

    #[cfg(target_os = "windows")]
    { Command::new("explorer").arg(&td).spawn().map_err(|e| e.to_string())?; }
    #[cfg(target_os = "linux")]
    { Command::new("xdg-open").arg(&td).spawn().map_err(|e| e.to_string())?; }
    Ok("Mapa 'tessdata' je otvorena!".into())
}
#[tauri::command]
fn uvezi_ocr_jezik(izvorna_putanja: String) -> Result<String, String> {
    let izvor = PathBuf::from(&izvorna_putanja);
    let naziv = izvor.file_name().ok_or("Neispravna datoteka.")?;
    let baza = if let Ok(appimage) = env::var("APPIMAGE") {
        PathBuf::from(appimage).parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
    } else if let Ok(exe) = env::current_exe() {
        exe.parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
    } else {
        PathBuf::from(".")
    };
    let folder = if baza.join("Tesseract-OCR").exists() { baza.join("Tesseract-OCR") } else { baza.join("tesseract-ocr") };
    let td = folder.join("tessdata");
    std::fs::create_dir_all(&td).map_err(|e| e.to_string())?;
    std::fs::copy(&izvor, td.join(naziv)).map_err(|e| format!("Greška pri kopiranju: {}", e))?;
    Ok(format!("Jezik '{}' je uspješno dodan!", naziv.to_string_lossy()))
}


#[tauri::command]
fn pokreni_ocr(ulazna_putanja: String, izlazna_putanja_bez_ekstenzije: String, jezik: String) -> Result<String, String> {
    let (tesseract_bin, tessdata_dir) = pronadji_tesseract()?;
    let mut cmd = Command::new(&tesseract_bin);
    cmd.arg(&ulazna_putanja).arg(&izlazna_putanja_bez_ekstenzije).arg("-l").arg(&jezik).arg("pdf");
    if let Some(td) = tessdata_dir { cmd.arg("--tessdata-dir").arg(td); }

    let izlaz = cmd.output().map_err(|e| format!("Greška Tesseracta: {}", e))?;
    if izlaz.status.success() {
        Ok("OCR uspješno završen! Pretraživi PDF je spremljen.".into())
    } else {
        Err(format!("Tesseract greška: {}", String::from_utf8_lossy(&izlaz.stderr)))
    }
}

fn preslovi_tekst(tekst: &str, jezik: &str) -> String {
    let mut rezultat = String::with_capacity(tekst.len());
    let znakovi: Vec<char> = tekst.chars().collect();
    let n = znakovi.len();

    for i in 0..n {
        let c = znakovi[i];
        let v = i + 1 < n && znakovi[i + 1].is_uppercase();
        let zamjena: Option<&str> = match jezik {
            "srp" => match c {
                'Љ' => Some(if v { "LJ" } else { "Lj" }), 'љ' => Some("lj"),
                'Њ' => Some(if v { "NJ" } else { "Nj" }), 'њ' => Some("nj"),
                'Џ' => Some(if v { "DŽ" } else { "Dž" }), 'џ' => Some("dž"),
                'Ђ' => Some("Đ"), 'ђ' => Some("đ"), 'Ћ' => Some("Ć"), 'ћ' => Some("ć"),
                'Ч' => Some("Č"), 'ч' => Some("č"), 'Ш' => Some("Š"), 'ш' => Some("š"),
                'Ж' => Some("Ž"), 'ж' => Some("ž"), 'Ј' => Some("J"), 'ј' => Some("j"),
                _ => None,
            },
            "mkd" => match c {
                'Љ' => Some(if v { "LJ" } else { "Lj" }), 'љ' => Some("lj"),
                'Њ' => Some(if v { "NJ" } else { "Nj" }), 'њ' => Some("nj"),
                'Џ' => Some(if v { "DŽ" } else { "Dž" }), 'џ' => Some("dž"),
                'Ѓ' => Some("Ǵ"), 'ѓ' => Some("ǵ"), 'Ќ' => Some("Ḱ"), 'ќ' => Some("ḱ"),
                'Ѕ' => Some(if v { "DZ" } else { "Dz" }), 'ѕ' => Some("dz"),
                'Ч' => Some("Č"), 'ч' => Some("č"), 'Ш' => Some("Š"), 'ш' => Some("š"),
                'Ж' => Some("Ž"), 'ж' => Some("ž"), 'Ј' => Some("J"), 'ј' => Some("j"),
                _ => None,
            },
            "bul" => match c {
                'Щ' => Some(if v { "SHT" } else { "Sht" }), 'щ' => Some("sht"),
                'Ю' => Some(if v { "YU" } else { "Yu" }), 'ю' => Some("yu"),
                'Я' => Some(if v { "YA" } else { "Ya" }), 'я' => Some("ya"),
                'Ч' => Some("Ch"), 'ч' => Some("ch"), 'Ш' => Some("Sh"), 'ш' => Some("sh"),
                'Ж' => Some("Zh"), 'ж' => Some("zh"), 'Ц' => Some("Ts"), 'ц' => Some("ts"),
                'Й' => Some("Y"), 'й' => Some("y"), 'Ъ' => Some("A"), 'ъ' => Some("a"),
                'Ь' => Some("Y"), 'ь' => Some("y"),
                _ => None,
            },
            "rus" => match c {
                'Щ' => Some(if v { "SHCH" } else { "Shch" }), 'щ' => Some("shch"),
                'Ё' => Some(if v { "YO" } else { "Yo" }), 'ё' => Some("yo"),
                'Ю' => Some(if v { "YU" } else { "Yu" }), 'ю' => Some("yu"),
                'Я' => Some(if v { "YA" } else { "Ya" }), 'я' => Some("ya"),
                'Ч' => Some("Ch"), 'ч' => Some("ch"), 'Ш' => Some("Sh"), 'ш' => Some("sh"),
                'Ж' => Some("Zh"), 'ж' => Some("zh"), 'Ц' => Some("Ts"), 'ц' => Some("ts"),
                'Й' => Some("Y"), 'й' => Some("y"), 'Ы' => Some("Y"), 'ы' => Some("y"),
                'Э' => Some("E"), 'э' => Some("e"), 'Ъ' | 'ъ' => Some(""), 'Ь' | 'ь' => Some("'"),
                _ => None,
            },
            "ukr" => match c {
                'Щ' => Some(if v { "SHCH" } else { "Shch" }), 'щ' => Some("shch"),
                'Ї' => Some(if v { "YI" } else { "Yi" }), 'ї' => Some("yi"),
                'Є' => Some(if v { "YE" } else { "Ye" }), 'є' => Some("ye"),
                'Ю' => Some(if v { "YU" } else { "Yu" }), 'ю' => Some("yu"),
                'Я' => Some(if v { "YA" } else { "Ya" }), 'я' => Some("ya"),
                'Ч' => Some("Ch"), 'ч' => Some("ch"), 'Ш' => Some("Sh"), 'ш' => Some("sh"),
                'Ж' => Some("Zh"), 'ж' => Some("zh"), 'Х' => Some("Kh"), 'х' => Some("kh"),
                'Ц' => Some("Ts"), 'ц' => Some("ts"), 'Г' => Some("H"), 'г' => Some("h"),
                'Ґ' => Some("G"), 'ґ' => Some("g"), 'И' => Some("Y"), 'и' => Some("y"),
                'І' => Some("I"), 'і' => Some("i"), 'Й' => Some("Y"), 'й' => Some("y"),
                'Ь' | 'ь' => Some("'"),
                _ => None,
            },
            _ => None,
        };
        if let Some(z) = zamjena { rezultat.push_str(z); continue; }
        let osnovno = match c {
            'А' => "A", 'а' => "a", 'Б' => "B", 'б' => "b", 'В' => "V", 'в' => "v",
            'Г' => "G", 'г' => "g", 'Д' => "D", 'д' => "d", 'Е' => "E", 'е' => "e",
            'З' => "Z", 'з' => "z", 'И' => "I", 'и' => "i", 'К' => "K", 'к' => "k",
            'Л' => "L", 'л' => "l", 'М' => "M", 'м' => "m", 'Н' => "N", 'н' => "n",
            'О' => "O", 'о' => "o", 'П' => "P", 'п' => "p", 'Р' => "R", 'р' => "r",
            'С' => "S", 'с' => "s", 'Т' => "T", 'т' => "t", 'У' => "U", 'у' => "u",
            'Ф' => "F", 'ф' => "f", 'Х' => "H", 'х' => "h", 'Ц' => "C", 'ц' => "c",
            _ => { rezultat.push(c); continue; }
        };
        rezultat.push_str(osnovno);
    }
    rezultat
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
    cid_font.set("DW", 550);
    let cid_font_id = doc.add_object(Object::Dictionary(cid_font));

    // ToUnicode CMap za ispravno kopiranje i pretraživanje teksta u novom PDF-u
    let mut cmap = String::from("/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def /CMapType 2 def\n1 begincodespacerange <0000> <FFFF> endcodespacerange\n");
    if let Ok(face) = ttf_parser::Face::parse(font_bytes, 0) {
        let mut parovi = Vec::new();
        for code in 0x0020u32..=0x0250u32 {
            if let Some(ch) = char::from_u32(code) {
                if let Some(gid) = face.glyph_index(ch) {
                    parovi.push(format!("<{:04X}> <{:04X}>", gid.0, code));
                }
            }
        }
        for chunk in parovi.chunks(100) {
            cmap.push_str(&format!("{} beginbfchar\n{}\nendbfchar\n", chunk.len(), chunk.join("\n")));
        }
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


fn ugradi_unicode_font(doc: &mut Document, naziv_fonta: &str) -> ObjectId {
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

    let mut type0 = lopdf::Dictionary::new();
    type0.set("Type", "Font");
    type0.set("Subtype", "Type0");
    type0.set("BaseFont", naziv_fonta);
    type0.set("Encoding", "Identity-H");
    type0.set("DescendantFonts", vec![Object::Reference(cid_font_id)]);
    doc.add_object(Object::Dictionary(type0))
}

#[tauri::command]
fn tekst_u_gid_bajtove(tekst: &str, font_bytes: &[u8]) -> Vec<u8> {
    let mut izlaz = Vec::with_capacity(tekst.len() * 2);
    if let Ok(face) = ttf_parser::Face::parse(font_bytes, 0) {
        for ch in tekst.chars() {
            let gid = face.glyph_index(ch).or_else(|| face.glyph_index('?')).map(|g| g.0).unwrap_or(0);
            izlaz.extend_from_slice(&gid.to_be_bytes());
        }
    }
    izlaz
}

fn procitaj_tounicode_mapu(doc: &Document, font_obj_id: ObjectId) -> std::collections::HashMap<u16, String> {
    let mut mapa = std::collections::HashMap::new();
    if let Ok(font_dict) = doc.get_object(font_obj_id).and_then(Object::as_dict) {
        if let Ok(tu_id) = font_dict.get(b"ToUnicode").and_then(Object::as_reference) {
            if let Ok(stream) = doc.get_object(tu_id).and_then(Object::as_stream) {
                if let Ok(raw) = stream.decompressed_content() {
                    let s = String::from_utf8_lossy(&raw);
                    for linija in s.lines() {
                        let l = linija.trim();
                        if l.starts_with('<') && l.ends_with('>') {
                            let dijelovi: Vec<&str> = l.split_whitespace().collect();
                            if dijelovi.len() == 2 {
                                let k = u16::from_str_radix(dijelovi[0].trim_matches(|c| c == '<' || c == '>'), 16).unwrap_or(0);
                                let v_hex = dijelovi[1].trim_matches(|c| c == '<' || c == '>');
                                let mut u16s = Vec::new();
                                for i in (0..v_hex.len()).step_by(4) {
                                    if i + 4 <= v_hex.len() {
                                        if let Ok(val) = u16::from_str_radix(&v_hex[i..i+4], 16) { u16s.push(val); }
                                    }
                                }
                                if !u16s.is_empty() { mapa.insert(k, String::from_utf16_lossy(&u16s)); }
                            }
                        }
                    }
                }
            }
        }
    }
    mapa
}

fn dekodiraj_s_mapom(bytes: &[u8], mapa: &std::collections::HashMap<u16, String>) -> String {
    if !mapa.is_empty() && bytes.len() % 2 == 0 {
        let mut res = String::new();
        for c in bytes.chunks_exact(2) {
            let k = u16::from_be_bytes([c[0], c[1]]);
            if let Some(val) = mapa.get(&k) { res.push_str(val); }
            else if let Some(ch) = char::from_u32(k as u32) { res.push(ch); }
        }
        return res;
    }
    dekodiraj_pdf_string(bytes)
}
#[tauri::command]
fn preslovi_pdf_u_novi_pdf(ulazna_putanja: String, izlazna_putanja: String, jezik: String, odabrani_font: String) -> Result<String, String> {
    let mut doc = Document::load(&ulazna_putanja).map_err(|e| format!("Greška pri otvaranju: {}", e))?;
    let (novi_font_id, font_bytes) = ugradi_unicode_font(&mut doc, &odabrani_font);
    let stranice: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();

    for (_, page_id) in stranice {
        let mut mape_fontova: std::collections::HashMap<Vec<u8>, std::collections::HashMap<u16, String>> = std::collections::HashMap::new();
        let mut lista_font_idova = Vec::new();

        if let Ok(page_dict) = doc.get_object(page_id).and_then(Object::as_dict) {
            if let Ok(res) = page_dict.get(b"Resources").and_then(Object::as_dict) {
                if let Ok(fonts) = res.get(b"Font").and_then(Object::as_dict) {
                    for (k, v) in fonts.iter() {
                        if let Ok(fid) = v.as_reference() { lista_font_idova.push((k.clone(), fid)); }
                    }
                }
            }
        }
        for (k, fid) in &lista_font_idova {
            mape_fontova.insert(k.clone(), procitaj_tounicode_mapu(&doc, *fid));
        }
        if let Ok(page_dict) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
            if let Ok(res) = page_dict.get_mut(b"Resources").and_then(Object::as_dict_mut) {
                if let Ok(fonts) = res.get_mut(b"Font").and_then(Object::as_dict_mut) {
                    for (k, _) in &lista_font_idova { fonts.set(k.clone(), Object::Reference(novi_font_id)); }
                }
            }
        }

        if let Ok(mut content) = doc.get_and_decode_page_content(page_id) {
            let prazna_mapa = std::collections::HashMap::new();
            let mut aktivna_mapa = &prazna_mapa;
            for op in &mut content.operations {
                if op.operator == "Tf" {
                    if let Some(Object::Name(ime)) = op.operands.first() {
                        aktivna_mapa = mape_fontova.get(ime).unwrap_or(&prazna_mapa);
                    }
                } else if op.operator == "Tj" || op.operator == "'" || op.operator == "\"" {
                    if let Some(Object::String(bytes, fmt)) = op.operands.last_mut() {
                        let lat = preslovi_tekst(&dekodiraj_s_mapom(bytes, aktivna_mapa), &jezik);
                        *bytes = tekst_u_gid_bajtove(&lat, &font_bytes);
                        *fmt = lopdf::StringFormat::Hexadecimal;
                    }
                } else if op.operator == "TJ" {
                    if let Some(Object::Array(arr)) = op.operands.first_mut() {
                        for item in arr.iter_mut() {
                            if let Object::String(bytes, fmt) = item {
                                let lat = preslovi_tekst(&dekodiraj_s_mapom(bytes, aktivna_mapa), &jezik);
                                *bytes = tekst_u_gid_bajtove(&lat, &font_bytes);
                                *fmt = lopdf::StringFormat::Hexadecimal;
                            }
                        }
                    }
                }
            }
            if let Ok(novi_sadrzaj) = content.encode() { let _ = doc.change_page_content(page_id, novi_sadrzaj); }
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
            dohvati_dostupne_ocr_jezike,
            otvori_tessdata_mapu,
            uvezi_ocr_jezik,
            preslovi_pdf_u_novi_pdf
        ])
        .run(tauri::generate_context!())
        .expect("Greška pri pokretanju aplikacije");
}
