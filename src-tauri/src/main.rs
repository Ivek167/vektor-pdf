#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use lopdf::{Document, Object, ObjectId};
use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

// 1. DOHVAT BROJA STRANICA PDF-a
#[tauri::command]
fn dohvati_broj_stranica(putanja: String) -> Result<usize, String> {
    let doc = Document::load(&putanja).map_err(|e| format!("Greška pri otvaranju PDF-a: {}", e))?;
    Ok(doc.get_pages().len())
}

// 2. SPAJANJE VIŠE PDF DOKUMENATA U JEDAN
#[tauri::command]
fn spoji_pdfove(ulazne_putanje: Vec<String>, izlazna_putanja: String) -> Result<String, String> {
    if ulazne_putanje.len() < 2 {
        return Err("Odaberite barem dva PDF dokumenta za spajanje.".into());
    }

    let mut max_id = 1;
    let mut pagenum = 1;
    let mut documents_pages = BTreeMap::new();
    let mut documents_objects = BTreeMap::new();

    for path in ulazne_putanje {
        let mut doc = Document::load(&path)
            .map_err(|e| format!("Greška pri učitavanju '{}': {}", path, e))?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        for (_, object_id) in doc.get_pages() {
            let old_object = doc
                .get_object(object_id)
                .map_err(|e| format!("Greška objekta: {}", e))?
                .clone();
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
    novi_doc
        .save(&izlazna_putanja)
        .map_err(|e| format!("Greška pri spremanju spojenog PDF-a: {}", e))?;

    Ok("PDF dokumenti su uspješno spojeni!".into())
}

// 3. IZDVAJANJE I PRESLAGIVANJE STRANICA (npr. redoslijed: [3, 1, 2])
#[tauri::command]
fn uredi_stranice_pdfa(
    ulazna_putanja: String,
    izlazna_putanja: String,
    novi_redoslijed: Vec<u32>,
) -> Result<String, String> {
    if novi_redoslijed.is_empty() {
        return Err("Niste odabrali nijednu stranicu.".into());
    }

    let mut doc = Document::load(&ulazna_putanja)
        .map_err(|e| format!("Greška pri otvaranju PDF-a: {}", e))?;
    let postojece_stranice = doc.get_pages();
    let ukupno = postojece_stranice.len() as u32;

    let mut odabrani_idovi: Vec<ObjectId> = Vec::new();
    for &br_str in &novi_redoslijed {
        if br_str == 0 || br_str > ukupno {
            return Err(format!("Stranica {} ne postoji (dokument ima {} str.).", br_str, ukupno));
        }
        if let Some(&obj_id) = postojece_stranice.get(&br_str) {
            // Ako se ista stranica ponavlja, kloniramo njezin objekt
            let novi_id = doc.add_object(
                doc.get_object(obj_id)
                    .map_err(|e| e.to_string())?
                    .clone(),
            );
            odabrani_idovi.push(novi_id);
        }
    }

    // Ažuriranje Pages stabla s novim redoslijedom
    let catalog = doc.catalog().map_err(|e| e.to_string())?;
    let pages_id = catalog
        .get(b"Pages")
        .and_then(Object::as_reference)
        .map_err(|e| e.to_string())?;

    let kids: Vec<Object> = odabrani_idovi
        .iter()
        .map(|&id| {
            if let Ok(dict) = doc.get_object_mut(id).and_then(Object::as_dict_mut) {
                dict.set("Parent", pages_id);
            }
            Object::Reference(id)
        })
        .collect();

    if let Ok(pages_dict) = doc.get_object_mut(pages_id).and_then(Object::as_dict_mut) {
        pages_dict.set("Kids", kids);
        pages_dict.set("Count", odabrani_idovi.len() as i64);
    }

    doc.prune_objects();
    doc.compress();
    doc.save(&izlazna_putanja)
        .map_err(|e| format!("Greška pri spremanju novog PDF-a: {}", e))?;

    Ok("Stranice su uspješno obrađene i spremljene!".into())
}

// 4. PRONALAZAK TESSERACT OCR-a (Portable mapa pored exe/AppImage ili sistemski na Linuxu)
fn pronadji_tesseract() -> Result<(PathBuf, Option<PathBuf>), String> {
    let baza_mapa = if let Ok(appimage_putanja) = env::var("APPIMAGE") {
        PathBuf::from(appimage_putanja)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf()
    } else if let Ok(exe_putanja) = env::current_exe() {
        exe_putanja
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf()
    } else {
        PathBuf::from(".")
    };

    let lokalni_folder = baza_mapa.join("tesseract-ocr");
    let lokalni_tessdata = lokalni_folder.join("tessdata");

    #[cfg(target_os = "windows")]
    {
        let lokalni_exe = lokalni_folder.join("tesseract.exe");
        if lokalni_exe.exists() {
            let td = if lokalni_tessdata.exists() { Some(lokalni_tessdata) } else { None };
            return Ok((lokalni_exe, td));
        }
        return Err("Mapa 'tesseract-ocr' s datotekom 'tesseract.exe' nije pronađena pored aplikacije.".into());
    }

    #[cfg(target_os = "linux")]
    {
        let lokalni_bin = lokalni_folder.join("tesseract");
        let bin = if lokalni_bin.exists() {
            lokalni_bin
        } else if Command::new("tesseract").arg("--version").output().is_ok() {
            PathBuf::from("tesseract")
        } else {
            return Err("Tesseract OCR nije pronađen ni pored aplikacije niti u sustavu (sudo apt install tesseract-ocr).".into());
        };

        let td = if lokalni_tessdata.exists() { Some(lokalni_tessdata) } else { None };
        return Ok((bin, td));
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    Err("Nepodržan operativni sustav za automatski OCR.".into())
}

// 5. POKRETANJE OCR-a ZA STVARANJE PRETRAŽIVOG PDF-a
#[tauri::command]
fn pokreni_ocr(
    ulazna_putanja: String,
    izlazna_putanja_bez_ekstenzije: String,
    jezik: String,
) -> Result<String, String> {
    let (tesseract_bin, tessdata_dir) = pronadji_tesseract()?;

    let mut cmd = Command::new(&tesseract_bin);
    cmd.arg(&ulazna_putanja)
        .arg(&izlazna_putanja_bez_ekstenzije)
        .arg("-l")
        .arg(&jezik)
        .arg("pdf");

    if let Some(td) = tessdata_dir {
        cmd.arg("--tessdata-dir").arg(td);
    }

    let izlaz = cmd
        .output()
        .map_err(|e| format!("Neuspjelo pokretanje Tesseracta: {}", e))?;

    if izlaz.status.success() {
        Ok("OCR uspješno završen! Pretraživi PDF je spremljen.".into())
    } else {
        let greska = String::from_utf8_lossy(&izlaz.stderr);
        Err(format!("Tesseract greška: {}", greska))
    }
}

// 6. PRESLOVLJAVANJE 5 ĆIRILICA U LATINICU (SR, MK, BG, RU, UA)
fn preslovi_tekst(tekst: &str, jezik: &str) -> String {
    let mut rezultat = String::with_capacity(tekst.len());
    let znakovi: Vec<char> = tekst.chars().collect();
    let n = znakovi.len();

    for i in 0..n {
        let c = znakovi[i];
        let sljedeci_veliki = i + 1 < n && znakovi[i + 1].is_uppercase();

        let zamjena: Option<&str> = match jezik {
            "srp" => match c {
                'Љ' => Some(if sljedeci_veliki { "LJ" } else { "Lj" }),
                'љ' => Some("lj"),
                'Њ' => Some(if sljedeci_veliki { "NJ" } else { "Nj" }),
                'њ' => Some("nj"),
                'Џ' => Some(if sljedeci_veliki { "DŽ" } else { "Dž" }),
                'џ' => Some("dž"),
                'Ђ' => Some("Đ"), 'ђ' => Some("đ"),
                'Ћ' => Some("Ć"), 'ћ' => Some("ć"),
                'Ч' => Some("Č"), 'ч' => Some("č"),
                'Ш' => Some("Š"), 'ш' => Some("š"),
                'Ж' => Some("Ž"), 'ж' => Some("ž"),
                'Ј' => Some("J"), 'ј' => Some("j"),
                _ => None,
            },
            "mkd" => match c {
                'Љ' => Some(if sljedeci_veliki { "LJ" } else { "Lj" }),
                'љ' => Some("lj"),
                'Њ' => Some(if sljedeci_veliki { "NJ" } else { "Nj" }),
                'њ' => Some("nj"),
                'Џ' => Some(if sljedeci_veliki { "DŽ" } else { "Dž" }),
                'џ' => Some("dž"),
                'Ѓ' => Some("Ǵ"), 'ѓ' => Some("ǵ"),
                'Ќ' => Some("Ḱ"), 'ќ' => Some("ḱ"),
                'Ѕ' => Some(if sljedeci_veliki { "DZ" } else { "Dz" }),
                'ѕ' => Some("dz"),
                'Ч' => Some("Č"), 'ч' => Some("č"),
                'Ш' => Some("Š"), 'ш' => Some("š"),
                'Ж' => Some("Ž"), 'ж' => Some("ž"),
                'Ј' => Some("J"), 'ј' => Some("j"),
                _ => None,
            },
            "bul" => match c {
                'Щ' => Some(if sljedeci_veliki { "SHT" } else { "Sht" }),
                'щ' => Some("sht"),
                'Ю' => Some(if sljedeci_veliki { "YU" } else { "Yu" }),
                'ю' => Some("yu"),
                'Я' => Some(if sljedeci_veliki { "YA" } else { "Ya" }),
                'я' => Some("ya"),
                'Ч' => Some("Ch"), 'ч' => Some("ch"),
                'Ш' => Some("Sh"), 'ш' => Some("sh"),
                'Ж' => Some("Zh"), 'ж' => Some("zh"),
                'Ц' => Some("Ts"), 'ц' => Some("ts"),
                'Й' => Some("Y"), 'й' => Some("y"),
                'Ъ' => Some("A"), 'ъ' => Some("a"),
                'Ь' => Some("Y"), 'ь' => Some("y"),
                _ => None,
            },
            "rus" => match c {
                'Щ' => Some(if sljedeci_veliki { "SHCH" } else { "Shch" }),
                'щ' => Some("shch"),
                'Ё' => Some(if sljedeci_veliki { "YO" } else { "Yo" }),
                'ё' => Some("yo"),
                'Ю' => Some(if sljedeci_veliki { "YU" } else { "Yu" }),
                'ю' => Some("yu"),
                'Я' => Some(if sljedeci_veliki { "YA" } else { "Ya" }),
                'я' => Some("ya"),
                'Ч' => Some(if sljedeci_veliki { "CH" } else { "Ch" }),
                'ч' => Some("ch"),
                'Ш' => Some(if sljedeci_veliki { "SH" } else { "Sh" }),
                'ш' => Some("sh"),
                'Ж' => Some(if sljedeci_veliki { "ZH" } else { "Zh" }),
                'ж' => Some("zh"),
                'Ц' => Some("Ts"), 'ц' => Some("ts"),
                'Й' => Some("Y"), 'й' => Some("y"),
                'Ы' => Some("Y"), 'ы' => Some("y"),
                'Э' => Some("E"), 'э' => Some("e"),
                'Ъ' | 'ъ' => Some(""),
                'Ь' | 'ь' => Some("'"),
                _ => None,
            },
            "ukr" => match c {
                'Щ' => Some(if sljedeci_veliki { "SHCH" } else { "Shch" }),
                'щ' => Some("shch"),
                'Ї' => Some(if sljedeci_veliki { "YI" } else { "Yi" }),
                'ї' => Some("yi"),
                'Є' => Some(if sljedeci_veliki { "YE" } else { "Ye" }),
                'є' => Some("ye"),
                'Ю' => Some(if sljedeci_veliki { "YU" } else { "Yu" }),
                'ю' => Some("yu"),
                'Я' => Some(if sljedeci_veliki { "YA" } else { "Ya" }),
                'я' => Some("ya"),
                'Ч' => Some(if sljedeci_veliki { "CH" } else { "Ch" }),
                'ч' => Some("ch"),
                'Ш' => Some(if sljedeci_veliki { "SH" } else { "Sh" }),
                'ш' => Some("sh"),
                'Ж' => Some(if sljedeci_veliki { "ZH" } else { "Zh" }),
                'ж' => Some("zh"),
                'Х' => Some(if sljedeci_veliki { "KH" } else { "Kh" }),
                'х' => Some("kh"),
                'Ц' => Some("Ts"), 'ц' => Some("ts"),
                'Г' => Some("H"), 'г' => Some("h"),
                'Ґ' => Some("G"), 'ґ' => Some("g"),
                'И' => Some("Y"), 'и' => Some("y"),
                'І' => Some("I"), 'і' => Some("i"),
                'Й' => Some("Y"), 'й' => Some("y"),
                'Ь' | 'ь' => Some("'"),
                _ => None,
            },
            _ => None,
        };

        if let Some(z) = zamjena {
            rezultat.push_str(z);
            continue;
        }

        // Zajednička osnovna ćirilična slova za sve jezike
        let osnovno = match c {
            'А' => "A", 'а' => "a",
            'Б' => "B", 'б' => "b",
            'В' => "V", 'в' => "v",
            'Г' => "G", 'г' => "g",
            'Д' => "D", 'д' => "d",
            'Е' => "E", 'е' => "e",
            'З' => "Z", 'з' => "z",
            'И' => "I", 'и' => "i",
            'К' => "K", 'к' => "k",
            'Л' => "L", 'л' => "l",
            'М' => "M", 'м' => "m",
            'Н' => "N", 'н' => "n",
            'О' => "O", 'о' => "o",
            'П' => "P", 'п' => "p",
            'Р' => "R", 'р' => "r",
            'С' => "S", 'с' => "s",
            'Т' => "T", 'т' => "t",
            'У' => "U", 'у' => "u",
            'Ф' => "F", 'ф' => "f",
            'Х' => "H", 'х' => "h",
            'Ц' => "C", 'ц' => "c",
            _ => {
                rezultat.push(c);
                continue;
            }
        };
        rezultat.push_str(osnovno);
    }

    rezultat
}

#[tauri::command]
fn preslovi_pdf_tekst(ulazna_putanja: String, jezik: String) -> Result<String, String> {
    let doc = Document::load(&ulazna_putanja)
        .map_err(|e| format!("Greška pri otvaranju PDF-a: {}", e))?;
    let stranice = doc.get_pages();
    let mut brojevi: Vec<u32> = stranice.keys().cloned().collect();
    brojevi.sort();

    let tekst = doc
        .extract_text(&brojevi)
        .map_err(|e| format!("Greška pri čitanju teksta iz PDF-a (možda je skeniran bez OCR-a?): {}", e))?;

    if tekst.trim().is_empty() {
        return Err("PDF ne sadrži tekstualni sloj. Prvo pokrenite OCR na ovom dokumentu!".into());
    }

    Ok(preslovi_tekst(&tekst, &jezik))
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            dohvati_broj_stranica,
            spoji_pdfove,
            uredi_stranice_pdfa,
            pokreni_ocr,
            preslovi_pdf_tekst
        ])
        .run(tauri::generate_context!())
        .expect("Greška pri pokretanju VektorPDF aplikacije");
}

