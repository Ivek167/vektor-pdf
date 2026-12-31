#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use lopdf::content::Operation;
use lopdf::{dictionary, Document, Encoding, Object, ObjectId, StringFormat};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

static FONT_DEJAVU_SANS: &[u8] = include_bytes!("../fonts/DejaVuSans.ttf");
static FONT_DEJAVU_SERIF: &[u8] = include_bytes!("../fonts/DejaVuSerif.ttf");
static FONT_LIB_SANS: &[u8] = include_bytes!("../fonts/LiberationSans.ttf");
static FONT_LIB_SERIF: &[u8] = include_bytes!("../fonts/LiberationSerif.ttf");
static FONT_NOTO_SANS: &[u8] = include_bytes!("../fonts/NotoSans.ttf");
static FONT_NOTO_SERIF: &[u8] = include_bytes!("../fonts/NotoSerif.ttf");

fn dohvati_bajtove_fonta(naziv: &str) -> &'static [u8] {
    match naziv {
        "LiberationSans" => FONT_LIB_SANS,
        "LiberationSerif" => FONT_LIB_SERIF,
        "NotoSans" => FONT_NOTO_SANS,
        "NotoSerif" => FONT_NOTO_SERIF,
        "DejaVuSerif" => FONT_DEJAVU_SERIF,
        _ => FONT_DEJAVU_SANS,
    }
}

fn pronadji_alat(win_ime: &str, lin_ime: &str) -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p_win = dir.join("tesseract-ocr").join(win_ime);
            if p_win.exists() {
                return p_win;
            }
            let p_lin = dir.join("tesseract-ocr").join(lin_ime);
            if p_lin.exists() {
                return p_lin;
            }
        }
    }
    #[cfg(target_os = "windows")]
    return PathBuf::from(win_ime);
    #[cfg(not(target_os = "windows"))]
    return PathBuf::from(lin_ime);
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
    pronadji_alat("tesseract.exe", "tesseract")
}

fn dohvati_pdftoppm_bin() -> PathBuf {
    pronadji_alat("pdftoppm.exe", "pdftoppm")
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
            let mut naslijedjeno = lopdf::Dictionary::new();
            let mut tren_id = Some(object_id);
            while let Some(id) = tren_id {
                if let Ok(dict) = doc.get_object(id).and_then(Object::as_dict) {
                    for kljuc in [b"Resources".as_slice(), b"MediaBox".as_slice(), b"CropBox".as_slice(), b"Rotate".as_slice()] {
                        if !naslijedjeno.has(kljuc) {
                            if let Ok(val) = dict.get(kljuc) {
                                naslijedjeno.set(kljuc, val.clone());
                            }
                        }
                    }
                    tren_id = dict.get(b"Parent").and_then(Object::as_reference).ok();
                } else {
                    break;
                }
            }

            if let Ok(mut page_dict) = doc.get_object(object_id).and_then(Object::as_dict).cloned() {
                for (k, v) in naslijedjeno.iter() {
                    if !page_dict.has(k) {
                        page_dict.set(k.clone(), v.clone());
                    }
                }
                documents_pages.insert(pagenum, (object_id, page_dict));
                pagenum += 1;
            }
        }
        documents_objects.extend(doc.objects);
    }

    let mut final_doc = Document::with_version("1.5");
    final_doc.objects = documents_objects;
    final_doc.max_id = max_id;

    let pages_id = final_doc.new_object_id();
    let mut kids = Vec::new();

    for (_, (object_id, mut dict)) in documents_pages {
        dict.set("Parent", pages_id);
        final_doc.objects.insert(object_id, Object::Dictionary(dict));
        kids.push(Object::Reference(object_id));
    }

    let mut pages_dict = lopdf::Dictionary::new();
    pages_dict.set("Type", "Pages");
    pages_dict.set("Kids", kids);
    pages_dict.set("Count", (pagenum - 1) as i64);
    final_doc.objects.insert(pages_id, Object::Dictionary(pages_dict));

    let catalog_id = final_doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id
    });
    final_doc.trailer.set("Root", catalog_id);

    final_doc.prune_objects();
    final_doc.compress();
    final_doc.save(&izlazna_putanja).map_err(|e| format!("Greška pri spremanju: {}", e))?;
    Ok("PDF datoteke su uspješno spojene!".into())
}
#[derive(serde::Deserialize)]
struct StranicaUredjivanje {
    broj: u32,
    rotacija: i64,
}

#[tauri::command]
fn uredi_stranice_pdfa(
    ulazna_putanja: String,
    izlazna_putanja: String,
    novi_redoslijed: Vec<StranicaUredjivanje>,
) -> Result<String, String> {
    if novi_redoslijed.is_empty() {
        return Err("Niste odabrali nijednu stranicu.".into());
    }
    let mut doc = Document::load(&ulazna_putanja).map_err(|e| format!("Greška pri otvaranju: {}", e))?;
    let sve_stranice = doc.get_pages();
    let mut novi_kids = Vec::new();

    for stavka in &novi_redoslijed {
        if let Some(&page_id) = sve_stranice.get(&stavka.broj) {
            if stavka.rotacija != 0 {
                let mut trenutna_rot = 0i64;
                let mut tren_id = Some(page_id);
                while let Some(id) = tren_id {
                    if let Ok(dict) = doc.get_object(id).and_then(Object::as_dict) {
                        if let Ok(r) = dict.get(b"Rotate").and_then(Object::as_i64) {
                            trenutna_rot = r;
                            break;
                        }
                        tren_id = dict.get(b"Parent").and_then(Object::as_reference).ok();
                    } else {
                        break;
                    }
                }
                let nova_rot = (trenutna_rot + stavka.rotacija).rem_euclid(360);
                if let Ok(page_dict) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
                    page_dict.set("Rotate", nova_rot);
                }
            }
            novi_kids.push(Object::Reference(page_id));
        }
    }

    if novi_kids.is_empty() {
        return Err("Odabrane stranice ne postoje u dokumentu.".into());
    }

    let catalog = doc.catalog().map_err(|e| format!("Greška kataloga: {}", e))?;
    let pages_id = catalog.get(b"Pages").and_then(Object::as_reference)
        .map_err(|e| format!("Greška Pages objekta: {}", e))?;

    if let Ok(pages_dict) = doc.get_object_mut(pages_id).and_then(Object::as_dict_mut) {
        pages_dict.set("Kids", novi_kids.clone());
        pages_dict.set("Count", novi_kids.len() as i64);
    }

    doc.prune_objects();
    doc.compress();
    doc.save(&izlazna_putanja).map_err(|e| format!("Greška pri spremanju: {}", e))?;
    Ok("Stranice su uspješno uređene, rotirane i spremljene!".into())
}
#[tauri::command]
fn komprimiraj_pdf(
    ulazna_putanja: String,
    izlazna_putanja: String,
    razina: String,
) -> Result<String, String> {
    let pocetna_velicina = fs::metadata(&ulazna_putanja).map(|m| m.len()).unwrap_or(0);

    if razina == "struktura" {
        let mut doc = Document::load(&ulazna_putanja).map_err(|e| format!("Greška pri otvaranju: {}", e))?;
        doc.prune_objects();
        doc.delete_zero_length_streams();
        doc.compress();
        doc.save(&izlazna_putanja).map_err(|e| format!("Greška pri spremanju: {}", e))?;
    } else {
        let dpi = if razina == "jaka" { "100" } else { "150" };
        let temp_dir = std::env::temp_dir().join("vektor_pdf_kompresija_temp");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).map_err(|e| format!("Greška privremene mape: {}", e))?;

        let prefix = temp_dir.join("str");
        let mut ppm_cmd = Command::new(dohvati_pdftoppm_bin());
        ppm_cmd.arg("-jpeg").arg("-jpegopt").arg("quality=75").arg("-r").arg(dpi).arg(&ulazna_putanja).arg(&prefix);
        #[cfg(target_os = "windows")]
        ppm_cmd.creation_flags(0x08000000);

        let ppm_out = ppm_cmd.output().map_err(|e| format!("pdftoppm greška: {}", e))?;
        if !ppm_out.status.success() {
            let _ = fs::remove_dir_all(&temp_dir);
            return Err(String::from_utf8_lossy(&ppm_out.stderr).into_owned());
        }

        let mut slike: Vec<PathBuf> = fs::read_dir(&temp_dir).map_err(|e| e.to_string())?
            .flatten().map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jpg"))
            .collect();
        slike.sort();

        if slike.is_empty() {
            let _ = fs::remove_dir_all(&temp_dir);
            return Err("Nije uspjela obrada stranica za kompresiju.".into());
        }

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut kids = Vec::new();

        for (idx, slika_path) in slike.iter().enumerate() {
            let img_bytes = fs::read(slika_path).map_err(|e| format!("Greška čitanja slike: {}", e))?;
            let (w_px, h_px) = procitaj_jpeg_dimenzije(&img_bytes).unwrap_or((1240, 1754));
            let dpi_f = dpi.parse::<f32>().unwrap_or(150.0);
            let w_pt = (w_px as f32 * 72.0 / dpi_f).round() as i64;
            let h_pt = (h_px as f32 * 72.0 / dpi_f).round() as i64;

            let mut img_dict = lopdf::Dictionary::new();
            img_dict.set("Type", "XObject");
            img_dict.set("Subtype", "Image");
            img_dict.set("Width", w_px as i64);
            img_dict.set("Height", h_px as i64);
            img_dict.set("ColorSpace", "DeviceRGB");
            img_dict.set("BitsPerComponent", 8);
            img_dict.set("Filter", "DCTDecode");
            let img_id = doc.add_object(lopdf::Stream::new(img_dict, img_bytes));

            let img_ime = format!("Im{}", idx + 1);
            let sadrzaj = format!("q {} 0 0 {} 0 0 cm /{} Do Q", w_pt, h_pt, img_ime);
            let content_id = doc.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), sadrzaj.into_bytes()));

            let mut xobj_dict = lopdf::Dictionary::new();
            xobj_dict.set(img_ime.as_bytes(), Object::Reference(img_id));

            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), w_pt.into(), h_pt.into()],
                "Resources" => dictionary! { "XObject" => xobj_dict },
                "Contents" => content_id,
            });
            kids.push(Object::Reference(page_id));
        }

        let _ = fs::remove_dir_all(&temp_dir);

        let mut pages_dict = lopdf::Dictionary::new();
        pages_dict.set("Type", "Pages");
        pages_dict.set("Kids", kids.clone());
        pages_dict.set("Count", kids.len() as i64);
        doc.objects.insert(pages_id, Object::Dictionary(pages_dict));

        let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog_id);
        doc.save(&izlazna_putanja).map_err(|e| format!("Greška pri spremanju: {}", e))?;
    }

    let konacna_velicina = fs::metadata(&izlazna_putanja).map(|m| m.len()).unwrap_or(0);
    let stara_kb = pocetna_velicina as f64 / 1024.0;
    let nova_kb = konacna_velicina as f64 / 1024.0;
    let usteda = if pocetna_velicina > 0 && konacna_velicina < pocetna_velicina {
        ((pocetna_velicina - konacna_velicina) as f64 / pocetna_velicina as f64) * 100.0
    } else {
        0.0
    };

    Ok(format!("Kompresija gotova! {:.1} KB → {:.1} KB (ušteda {:.1}%)", stara_kb, nova_kb, usteda))
}

fn procitaj_jpeg_dimenzije(data: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 9 < data.len() {
        if data[i] != 0xFF { break; }
        let marker = data[i + 1];
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        if matches!(marker, 0xC0 | 0xC1 | 0xC2) {
            let h = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
            let w = u16::from_be_bytes([data[i + 7], data[i + 8]]) as u32;
            return Some((w, h));
        }
        i += 2 + len;
    }
    None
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
                    if stem != "osd" { jezici.push(stem.to_string()); }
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
fn pokreni_ocr(ulazna_putanja: String, izlazna_putanja_bez_ekstenzije: String, jezik: String) -> Result<String, String> {
    let temp_dir = std::env::temp_dir().join("vektor_pdf_ocr_temp");
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).map_err(|e| format!("Greška privremene mape: {}", e))?;

    let prefix = temp_dir.join("stranica");
    let mut ppm_cmd = Command::new(dohvati_pdftoppm_bin());
    ppm_cmd.arg("-png").arg("-r").arg("200").arg(&ulazna_putanja).arg(&prefix);
    #[cfg(target_os = "windows")]
    ppm_cmd.creation_flags(0x08000000);

    let ppm_out = ppm_cmd.output().map_err(|e| format!("pdftoppm greška: {}", e))?;
    if !ppm_out.status.success() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(String::from_utf8_lossy(&ppm_out.stderr).into_owned());
    }

    let mut slike: Vec<PathBuf> = fs::read_dir(&temp_dir).map_err(|e| e.to_string())?
        .flatten().map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("png"))
        .collect();
    slike.sort();

    let popis_path = temp_dir.join("popis.txt");
    let popis_tekst: String = slike.iter().map(|p| format!("{}\n", p.to_string_lossy())).collect();
    fs::write(&popis_path, popis_tekst).map_err(|e| format!("Greška popisa slika: {}", e))?;

    let tessdata_dir = dohvati_tessdata_putanju();
    let mut cmd = Command::new(dohvati_tesseract_bin());
    if tessdata_dir.exists() {
        cmd.arg("--tessdata-dir").arg(&tessdata_dir);
    }
    cmd.arg(&popis_path).arg(&izlazna_putanja_bez_ekstenzije).arg("-l").arg(&jezik).arg("pdf");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000);

    let output = cmd.output().map_err(|e| format!("Tesseract greška: {}", e))?;
    let _ = fs::remove_dir_all(&temp_dir);

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok("Pretraživi OCR PDF je uspješno spremljen!".into())
}
fn preslovi_tekst(tekst: &str, jezik: &str) -> String {
    let chars: Vec<char> = tekst.chars().collect();
    let mut izlaz = String::with_capacity(tekst.len());
    let je_yuscii_jezik = matches!(jezik, "srp" | "hrv" | "bos" | "cg");

    for (i, &ch) in chars.iter().enumerate() {
        let slj_vel = chars.get(i + 1).map(|c| c.is_uppercase()).unwrap_or(false);
        let preth_vel = i > 0 && chars.get(i - 1).map(|c| c.is_uppercase()).unwrap_or(false);
        let sve_vel = slj_vel || preth_vel;

        let zamjena = match (jezik, ch) {
            (_, 'А') => "A", (_, 'а') => "a", (_, 'Б') => "B", (_, 'б') => "b",
            (_, 'В') => "V", (_, 'в') => "v", (_, 'Г') => "G", (_, 'г') => "g",
            (_, 'Д') => "D", (_, 'д') => "d", (_, 'Е') => "E", (_, 'е') => "e",
            (_, 'Ж') => "Ž", (_, 'ж') => "ž", (_, 'З') => "Z", (_, 'з') => "z",
            (_, 'И') => "I", (_, 'и') => "i", (_, 'Й') => "J", (_, 'й') => "j",
            (_, 'К') => "K", (_, 'к') => "k", (_, 'Л') => "L", (_, 'л') => "l",
            (_, 'М') => "M", (_, 'м') => "m", (_, 'Н') => "N", (_, 'н') => "n",
            (_, 'О') => "O", (_, 'о') => "o", (_, 'П') => "P", (_, 'п') => "p",
            (_, 'Р') => "R", (_, 'р') => "r", (_, 'С') => "S", (_, 'с') => "s",
            (_, 'Т') => "T", (_, 'т') => "t", (_, 'У') => "U", (_, 'у') => "u",
            (_, 'Ф') => "F", (_, 'ф') => "f", (_, 'Х') => "H", (_, 'х') => "h",
            (_, 'Ц') => "C", (_, 'ц') => "c", (_, 'Ч') => "Č", (_, 'ч') => "č",
            (_, 'Ш') => "Š", (_, 'ш') => "š", (_, 'Ђ') => "Đ", (_, 'ђ') => "đ",
            (_, 'Ј') => "J", (_, 'ј') => "j",
            (_, 'Љ') => if sve_vel { "LJ" } else { "Lj" }, (_, 'љ') => "lj",
            (_, 'Њ') => if sve_vel { "NJ" } else { "Nj" }, (_, 'њ') => "nj",
            (_, 'Ћ') => "Ć", (_, 'ћ') => "ć",
            (_, 'Џ') => if sve_vel { "DŽ" } else { "Dž" }, (_, 'џ') => "dž",
            (_, 'Ѓ') => if sve_vel { "GJ" } else { "Gj" }, (_, 'ѓ') => "gj",
            (_, 'Ѕ') => if sve_vel { "DZ" } else { "Dz" }, (_, 'ѕ') => "dz",
            (_, 'Ќ') => if sve_vel { "KJ" } else { "Kj" }, (_, 'ќ') => "kj",
            ("bul" | "bg", 'Щ') => if sve_vel { "ŠT" } else { "Št" },
            ("bul" | "bg", 'щ') => "št",
            (_, 'Щ') => if sve_vel { "ŠČ" } else { "Šč" }, (_, 'щ') => "šč",
            ("bul" | "bg", 'Ъ') => "Ă", ("bul" | "bg", 'ъ') => "ă",
            (_, 'Ъ') | (_, 'ъ') | (_, 'Ь') | (_, 'ь') => "",
            (_, 'Ы') => "Y", (_, 'ы') => "y", (_, 'Э') => "E", (_, 'э') => "e",
            (_, 'Ю') => if sve_vel { "JU" } else { "Ju" }, (_, 'ю') => "ju",
            (_, 'Я') => if sve_vel { "JA" } else { "Ja" }, (_, 'я') => "ja",
            (_, 'Є') => if sve_vel { "JE" } else { "Je" }, (_, 'є') => "je",
            (_, 'І') => "I", (_, 'і') => "i",
            (_, 'Ї') => if sve_vel { "JI" } else { "Ji" }, (_, 'ї') => "ji",
            (_, 'Ґ') => "G", (_, 'ґ') => "g",
            (_, '{') if je_yuscii_jezik => "š", (_, '[') if je_yuscii_jezik => "Š",
            (_, '}') if je_yuscii_jezik => "ć", (_, ']') if je_yuscii_jezik => "Ć",
            (_, '|') if je_yuscii_jezik => "đ", (_, '\\') if je_yuscii_jezik => "Đ",
            (_, '`') if je_yuscii_jezik => "ž", (_, '@') if je_yuscii_jezik => "Ž",
            (_, '~') if je_yuscii_jezik => "č", (_, '^') if je_yuscii_jezik => "Č",
            (_, 'q') if je_yuscii_jezik => "lj",
            (_, 'Q') if je_yuscii_jezik => if sve_vel { "LJ" } else { "Lj" },
            (_, 'w') if je_yuscii_jezik => "nj",
            (_, 'W') if je_yuscii_jezik => if sve_vel { "NJ" } else { "Nj" },
            (_, 'x') if je_yuscii_jezik => "dž",
            (_, 'X') if je_yuscii_jezik => if sve_vel { "DŽ" } else { "Dž" },
            _ => { izlaz.push(ch); continue; }
        };
        izlaz.push_str(zamjena);
    }
    izlaz
}
fn tekst_u_gid_bajtove(tekst: &str, font_bytes: &[u8]) -> Vec<u8> {
    let mut bajtovi = Vec::with_capacity(tekst.len() * 2);
    if let Ok(face) = ttf_parser::Face::parse(font_bytes, 0) {
        for ch in tekst.chars() {
            let gid = face.glyph_index(ch).map(|g| g.0).unwrap_or(0);
            bajtovi.extend_from_slice(&gid.to_be_bytes());
        }
    }
    bajtovi
}

fn izvuci_hex_tokene(s: &str) -> Vec<String> {
    let mut res = Vec::new();
    let mut tren = String::new();
    let mut unutra = false;
    for ch in s.chars() {
        if ch == '<' {
            unutra = true;
            tren.clear();
        } else if ch == '>' && unutra {
            unutra = false;
            res.push(tren.clone());
        } else if unutra && !ch.is_whitespace() {
            tren.push(ch);
        }
    }
    res
}

fn ucitaj_tounicode_tablicu(doc: &Document, font_dict: &lopdf::Dictionary) -> HashMap<u16, String> {
    let mut mapa = HashMap::new();
    let mut stream_id_opt = font_dict.get(b"ToUnicode").ok().and_then(|o| o.as_reference().ok());

    if stream_id_opt.is_none() {
        let desc_obj = match font_dict.get(b"DescendantFonts") {
            Ok(Object::Reference(id)) => doc.get_object(*id).ok(),
            Ok(obj) => Some(obj),
            Err(_) => None,
        };
        if let Some(Object::Array(desc)) = desc_obj {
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

    let hex_u_tekst = |c: &str| -> String {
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
            for par in izvuci_hex_tokene(blok).chunks_exact(2) {
                if let Ok(k) = u16::from_str_radix(&par[0], 16) {
                    mapa.insert(k, hex_u_tekst(&par[1]));
                }
            }
        }
    }

    for dio in tekst.split("beginbfrange").skip(1) {
        if let Some(blok) = dio.split("endbfrange").next() {
            for trojka in izvuci_hex_tokene(blok).chunks_exact(3) {
                if let (Ok(start), Ok(end)) = (u16::from_str_radix(&trojka[0], 16), u16::from_str_radix(&trojka[1], 16)) {
                    let bazni = hex_u_tekst(&trojka[2]);
                    if let Some(prvi_char) = bazni.chars().next() {
                        let baza_u32 = prvi_char as u32;
                        for (offset, code) in (start..=end).enumerate() {
                            if let Some(ch) = char::from_u32(baza_u32 + offset as u32) {
                                mapa.insert(code, ch.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    mapa
}
fn dekodiraj_pdf_bajtove(tounicode: Option<&HashMap<u16, String>>, enc: Option<&Encoding>, bytes: &[u8]) -> String {
    if let Some(mapa) = tounicode {
        if !mapa.is_empty() {
            let max_kljuc = mapa.keys().copied().max().unwrap_or(0);
            let je_jednobajtni = max_kljuc <= 0x00FF;

            if !je_jednobajtni && bytes.len() >= 2 && bytes.len() % 2 == 0 {
                let mut out = String::new();
                let mut pronadjeno = false;
                for c in bytes.chunks_exact(2) {
                    let kod = u16::from_be_bytes([c[0], c[1]]);
                    if let Some(s) = mapa.get(&kod) {
                        out.push_str(s);
                        pronadjeno = true;
                    } else if kod == 0x0003 {
                        out.push(' ');
                    }
                }
                if pronadjeno { return out; }
            }

            let mut out = String::new();
            let mut pronadjeno = false;
            for &b in bytes {
                if let Some(s) = mapa.get(&(b as u16)) {
                    out.push_str(s);
                    pronadjeno = true;
                } else if b >= 0x20 {
                    out.push(b as char);
                }
            }
            if pronadjeno { return out; }
        }
    }
    if let Some(e) = enc {
        if let Ok(txt) = Document::decode_text(e, bytes) {
            if !txt.contains('\u{FFFD}') && !txt.is_empty() { return txt; }
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}
fn ugradi_unicode_font(doc: &mut Document, naziv_fonta: &str) -> (ObjectId, &'static [u8]) {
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
    let rasponi = [0x0020u32..=0x0250u32, 0x2010u32..=0x203Au32];

    if let Ok(face) = ttf_parser::Face::parse(font_bytes, 0) {
        let upem = face.units_per_em() as f32;
        for raspon in rasponi {
            for code in raspon {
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
    if !sirine_w.is_empty() { cid_font.set("W", sirine_w); }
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
    (doc.add_object(Object::Dictionary(type0)), font_bytes)
}
fn dodaj_font_u_resurse_objekta(doc: &mut Document, target_id: ObjectId, font_key: &[u8], font_id: ObjectId) {
    let dict_opt = match doc.get_object(target_id) {
        Ok(Object::Dictionary(d)) => Some(d),
        Ok(Object::Stream(s)) => Some(&s.dict),
        _ => None,
    };
    let res_ref = dict_opt.and_then(|d| d.get(b"Resources").ok()).and_then(|o| o.as_reference().ok());

    if let Some(r_id) = res_ref {
        let font_ref = doc.get_object(r_id).and_then(Object::as_dict).ok()
            .and_then(|d| d.get(b"Font").ok()).and_then(|o| o.as_reference().ok());
        if let Some(f_id) = font_ref {
            if let Ok(f_dict) = doc.get_object_mut(f_id).and_then(Object::as_dict_mut) {
                f_dict.set(font_key, Object::Reference(font_id));
            }
        } else if let Ok(r_dict) = doc.get_object_mut(r_id).and_then(Object::as_dict_mut) {
            if let Ok(f_dict) = r_dict.get_mut(b"Font").and_then(Object::as_dict_mut) {
                f_dict.set(font_key, Object::Reference(font_id));
            } else {
                r_dict.set("Font", dictionary! { font_key => Object::Reference(font_id) });
            }
        }
    } else {
        let font_ref = match doc.get_object(target_id) {
            Ok(Object::Dictionary(d)) => d.get(b"Font").ok().and_then(|o| o.as_reference().ok()),
            _ => None,
        };
        if let Some(f_id) = font_ref {
            if let Ok(f_dict) = doc.get_object_mut(f_id).and_then(Object::as_dict_mut) {
                f_dict.set(font_key, Object::Reference(font_id));
            }
        } else {
            let mut_dict_opt = match doc.get_object_mut(target_id) {
                Ok(Object::Dictionary(d)) => Some(d),
                Ok(Object::Stream(s)) => Some(&mut s.dict),
                _ => None,
            };
            if let Some(d) = mut_dict_opt {
                if let Ok(r_dict) = d.get_mut(b"Resources").and_then(Object::as_dict_mut) {
                    if let Ok(f_dict) = r_dict.get_mut(b"Font").and_then(Object::as_dict_mut) {
                        f_dict.set(font_key, Object::Reference(font_id));
                    } else {
                        r_dict.set("Font", dictionary! { font_key => Object::Reference(font_id) });
                    }
                } else {
                    d.set("Resources", dictionary! { "Font" => dictionary! { font_key => Object::Reference(font_id) } });
                }
            }
        }
    }
}
fn pretvori_operacije(
    operacije: &[Operation],
    font_encodings: &HashMap<Vec<u8>, Encoding>,
    font_tounicode: &HashMap<Vec<u8>, HashMap<u16, String>>,
    novi_font_kljuc: &[u8],
    jezik: &str,
    font_bytes: &[u8],
    sirina_teksta: i64,
) -> (Vec<Operation>, bool) {
    let mut aktivni_enc: Option<&Encoding> = None;
    let mut aktivni_tu: Option<&HashMap<u16, String>> = None;
    let mut nove_op = Vec::with_capacity(operacije.len());
    let mut promijenjeno = false;
    let mut zadnji_y: Option<f32> = None;
    let tz_val = sirina_teksta.clamp(75, 110);

    let izvuci_broj = |obj: Option<&Object>| -> f32 {
        match obj {
            Some(Object::Real(r)) => *r,
            Some(Object::Integer(i)) => *i as f32,
            _ => 0.0,
        }
    };

    for op in operacije {
        match op.operator.as_str() {
            "Tf" => {
                if let Some(Object::Name(ime)) = op.operands.first() {
                    aktivni_enc = font_encodings.get(ime);
                    aktivni_tu = font_tounicode.get(ime);
                }
                let vel = op.operands.get(1).cloned().unwrap_or(Object::Real(11.0));
                nove_op.push(Operation::new("Tf", vec![Object::Name(novi_font_kljuc.to_vec()), vel]));
                nove_op.push(Operation::new("Tz", vec![Object::Integer(tz_val)]));
            }
            "Td" | "TD" => {
                let dx = izvuci_broj(op.operands.first());
                let dy = izvuci_broj(op.operands.get(1));
                if dy.abs() > 0.5 || dx < -10.0 || zadnji_y.is_none() {
                    nove_op.push(op.clone());
                    zadnji_y = Some(dy);
                }
            }
            "Tm" => {
                let novi_y = izvuci_broj(op.operands.get(5));
                let isti_red = zadnji_y.map(|y| (y - novi_y).abs() < 0.5).unwrap_or(false);
                if !isti_red {
                    nove_op.push(op.clone());
                    zadnji_y = Some(novi_y);
                }
            }
            "Tj" => {
                if let Some(Object::String(bytes, _)) = op.operands.last() {
                    let cir = dekodiraj_pdf_bajtove(aktivni_tu, aktivni_enc, bytes);
                    let lat = preslovi_tekst(&cir, jezik);
                    let gid = tekst_u_gid_bajtove(&lat, font_bytes);
                    nove_op.push(Operation::new("Tj", vec![Object::String(gid, StringFormat::Hexadecimal)]));
                    promijenjeno = true;
                }
            }
            "'" | "\"" => {
                let mut kopija = op.clone();
                if let Some(Object::String(bytes, _)) = kopija.operands.last_mut() {
                    let cir = dekodiraj_pdf_bajtove(aktivni_tu, aktivni_enc, bytes);
                    let lat = preslovi_tekst(&cir, jezik);
                    *bytes = tekst_u_gid_bajtove(&lat, font_bytes);
                    promijenjeno = true;
                }
                nove_op.push(kopija);
            }
            "TJ" => {
                if let Some(Object::Array(arr)) = op.operands.first() {
                    let mut spojeni_cir = String::new();
                    for item in arr {
                        match item {
                            Object::String(bytes, _) => {
                                spojeni_cir.push_str(&dekodiraj_pdf_bajtove(aktivni_tu, aktivni_enc, bytes));
                            }
                            Object::Integer(n) if *n <= -120 => {
                                if !spojeni_cir.ends_with(' ') { spojeni_cir.push(' '); }
                            }
                            Object::Real(r) if *r <= -120.0 => {
                                if !spojeni_cir.ends_with(' ') { spojeni_cir.push(' '); }
                            }
                            _ => {}
                        }
                    }
                    let lat = preslovi_tekst(&spojeni_cir, jezik);
                    let gid = tekst_u_gid_bajtove(&lat, font_bytes);
                    nove_op.push(Operation::new("Tj", vec![Object::String(gid, StringFormat::Hexadecimal)]));
                    promijenjeno = true;
                }
            }
            _ => nove_op.push(op.clone()),
        }
    }
    (nove_op, promijenjeno)
}
fn dohvati_fontove_objekta(doc: &Document, obj_id: ObjectId) -> Vec<(Vec<u8>, ObjectId)> {
    let mut rezultat = Vec::new();
    let dict_opt = match doc.get_object(obj_id) {
        Ok(Object::Dictionary(d)) => Some(d),
        Ok(Object::Stream(s)) => Some(&s.dict),
        _ => None,
    };
    let Some(dict) = dict_opt else { return rezultat; };

    let res_opt = match dict.get(b"Resources") {
        Ok(Object::Reference(r_id)) => doc.get_object(*r_id).and_then(Object::as_dict).ok(),
        Ok(Object::Dictionary(d)) => Some(d),
        _ => None,
    };
    let Some(res) = res_opt else { return rezultat; };

    let f_dict_opt = match res.get(b"Font") {
        Ok(Object::Reference(f_id)) => doc.get_object(*f_id).and_then(Object::as_dict).ok(),
        Ok(Object::Dictionary(d)) => Some(d),
        _ => None,
    };
    if let Some(f_dict) = f_dict_opt {
        for (ime, val) in f_dict.iter() {
            if let Ok(fid) = val.as_reference() {
                rezultat.push((ime.clone(), fid));
            }
        }
    }
    rezultat
}

#[tauri::command]
fn preslovi_pdf_u_novi_pdf(
    ulazna_putanja: String,
    izlazna_putanja: String,
    jezik: String,
    odabrani_font: String,
    sirina_teksta: Option<i64>,
) -> Result<String, String> {
    let mut doc = Document::load(&ulazna_putanja).map_err(|e| format!("Greška pri otvaranju: {}", e))?;
    if doc.get_pages().is_empty() {
        return Err("PDF nema stranica.".into());
    }

    let (font_id, font_bytes) = ugradi_unicode_font(&mut doc, &odabrani_font);
    let novi_font_kljuc = b"FVektorLat";
    let svi_idjevi: Vec<ObjectId> = doc.objects.keys().copied().collect();

    for obj_id in svi_idjevi {
        let mut izmijenjen_sadrzaj = None;
        let je_stranica = doc.get_object(obj_id).and_then(Object::as_dict)
            .map(|d| d.get(b"Type").and_then(Object::as_name).map(|n| n == b"Page").unwrap_or(false))
            .unwrap_or(false);

        let content_res = if je_stranica {
            doc.get_and_decode_page_content(obj_id)
        } else if let Ok(stream) = doc.get_object(obj_id).and_then(Object::as_stream) {
            let je_form = stream.dict.get(b"Subtype").and_then(Object::as_name).map(|n| n == b"Form").unwrap_or(false);
            if je_form {
                let raw = stream.decompressed_content().unwrap_or_else(|_| stream.content.clone());
                lopdf::content::Content::decode(&raw)
            } else {
                Err(lopdf::Error::Type)
            }
        } else {
            Err(lopdf::Error::Type)
        };

        if let Ok(mut content) = content_res {
            let lokalni_fontovi = dohvati_fontove_objekta(&doc, obj_id);
            let mut font_encodings: HashMap<Vec<u8>, Encoding> = HashMap::new();
            let mut font_tounicode: HashMap<Vec<u8>, HashMap<u16, String>> = HashMap::new();

            for (ime, fid) in &lokalni_fontovi {
                if let Ok(fdict) = doc.get_object(*fid).and_then(Object::as_dict) {
                    if let Ok(enc) = fdict.get_font_encoding(&doc) { font_encodings.insert(ime.clone(), enc); }
                    let tu = ucitaj_tounicode_tablicu(&doc, fdict);
                    if !tu.is_empty() { font_tounicode.insert(ime.clone(), tu); }
                }
            }

            let (nove_op, promijenjeno) = pretvori_operacije(
                &content.operations, &font_encodings, &font_tounicode, novi_font_kljuc, &jezik, font_bytes, sirina_teksta.unwrap_or(95)
            );
            if promijenjeno {
                content.operations = nove_op;
                if let Ok(encoded) = content.encode() { izmijenjen_sadrzaj = Some(encoded); }
            }
        }

        if let Some(encoded) = izmijenjen_sadrzaj {
            dodaj_font_u_resurse_objekta(&mut doc, obj_id, novi_font_kljuc, font_id);
            if je_stranica {
                let novi_stream_id = doc.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), encoded));
                if let Ok(page_dict) = doc.get_object_mut(obj_id).and_then(Object::as_dict_mut) {
                    page_dict.set("Contents", Object::Reference(novi_stream_id));
                }
            } else if let Ok(stream) = doc.get_object_mut(obj_id).and_then(Object::as_stream_mut) {
                stream.set_plain_content(encoded);
            }
        }
    }

    doc.compress();
    doc.save(&izlazna_putanja).map_err(|e| format!("Greška pri spremanju: {}", e))?;
    Ok("PDF je uspješno preslovljen na latinicu!".into())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            dohvati_broj_stranica, spoji_pdfove, uredi_stranice_pdfa,
            pokreni_ocr, dohvati_dostupne_ocr_jezike, otvori_tessdata_mapu,
            uvezi_ocr_jezik, preslovi_pdf_u_novi_pdf, komprimiraj_pdf
        ])
        .run(tauri::generate_context!())
        .expect("Greška pri pokretanju aplikacije");
}
