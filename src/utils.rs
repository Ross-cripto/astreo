use std::path::Path;

pub fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub fn plural(count: usize, singular: &str, plural: &str) -> String {
    let noun = if count == 1 { singular } else { plural };
    format!("{count} {noun}")
}

pub fn unchanged_lines_label(count: usize) -> String {
    format!("{} sin cambios", plural(count, "línea", "líneas"))
}

pub fn too_long_label(lines: usize) -> String {
    const LINES_PER_MILLION: usize = 1_000_000;
    const LINES_PER_THOUSAND: usize = 1_000;
    if lines >= LINES_PER_MILLION {
        let millions = format!("{:.1}", lines as f64 / LINES_PER_MILLION as f64).replace('.', ",");
        return format!("Archivo demasiado largo · {millions} M líneas");
    }
    let thousands = lines / LINES_PER_THOUSAND;
    let remainder = lines % LINES_PER_THOUSAND;
    if thousands > 0 {
        return format!("Archivo demasiado largo · {thousands}.{remainder:03} líneas");
    }
    format!("Archivo demasiado largo · {lines} líneas")
}
