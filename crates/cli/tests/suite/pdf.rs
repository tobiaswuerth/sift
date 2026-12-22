pub(crate) fn pdf(pages: &[Option<&str>]) -> Vec<u8> {
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        Vec::new(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
    ];
    let mut kids = Vec::new();
    for page in pages {
        let number = objects.len().saturating_add(1);
        kids.push(format!("{number} 0 R"));
        objects.push(dictionary(page.map(|_| number.saturating_add(1))));
        objects.extend(page.map(stream));
    }
    let tree = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), kids.len()).into_bytes();
    objects.splice(1..2, [tree]);
    assembled(&objects)
}

fn dictionary(contents: Option<usize>) -> Vec<u8> {
    let reference = contents.map_or_else(String::new, |number| format!(" /Contents {number} 0 R"));
    let resources = "/Resources << /Font << /F1 3 0 R >> >>";
    format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] {resources}{reference} >>").into_bytes()
}

fn stream(line: &str) -> Vec<u8> {
    let data = format!("BT /F1 12 Tf 72 720 Td ({line}) Tj ET");
    format!("<< /Length {} >>\nstream\n{data}\nendstream", data.len()).into_bytes()
}

fn assembled(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut file = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (number, body) in (1_u32..).zip(objects) {
        offsets.push(file.len());
        file.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        file.extend_from_slice(body);
        file.extend_from_slice(b"\nendobj\n");
    }
    let entries: Vec<String> = offsets.iter().map(|offset| format!("{offset:010} 00000 n \n")).collect();
    let size = objects.len().saturating_add(1);
    let tail = format!(
        "xref\n0 {size}\n0000000000 65535 f \n{}trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        entries.concat(),
        file.len()
    );
    file.extend_from_slice(tail.as_bytes());
    file
}
