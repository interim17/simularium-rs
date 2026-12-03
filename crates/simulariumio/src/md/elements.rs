//! What the Python converter asks MDAnalysis about chemical elements:
//! guessing an atom's element from its name, and the element's size and
//! colour. The data is in [`super::tables`].

use super::tables::{ATOM_ELEMENTS, ELEMENTS, JMOL_COLORS, VDW_RADII};

/// Finds `key` in one of the tables of pairs. Generic over the value type
/// `V` so it serves the text tables and the radius table alike; `V: Copy`
/// lets it return the value itself rather than a reference.
fn lookup<V: Copy>(table: &[(&str, V)], key: &str) -> Option<V> {
    table
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| *value)
}

/// Guesses the element of an atom from its name, e.g. `CA2+` -> `CA`,
/// `HB1` -> `H`, `type_27` -> `T`
/// (MDAnalysis 2.9.0: `DefaultGuesser.guess_atom_element`).
///
/// The name is looked up in a table of special cases; failing that, digits
/// and `*+-` are removed and the name is shortened from the right until its
/// start or end is a known element symbol. With no match, the answer is the
/// first letter. The result is in upper case.
pub(crate) fn guess_atom_element(atom_name: &str) -> String {
    if atom_name.is_empty() {
        return String::new();
    }
    if let Some(element) = lookup(ATOM_ELEMENTS, &atom_name.to_uppercase()) {
        return element.to_string();
    }
    let no_symbols: String = atom_name
        .chars()
        .filter(|c| !matches!(c, '*' | '+' | '-'))
        .collect();
    let stripped: String = no_symbols
        .chars()
        .filter(|c| !c.is_ascii_digit())
        .collect::<String>()
        .to_uppercase();
    if let Some(element) = lookup(ATOM_ELEMENTS, &stripped) {
        return element.to_string();
    }

    // A list of characters rather than a `String`, so that "all but the
    // last" and "all but the first" are plain slices.
    let mut name: Vec<char> = stripped.chars().collect();
    let as_element = |candidate: &[char]| -> Option<String> {
        let text: String = candidate.iter().collect();
        ELEMENTS.contains(&text.as_str()).then_some(text)
    };
    while let Some(&first) = name.first() {
        let without_last = &name[..name.len() - 1];
        let without_first = &name[1..];
        // `or_else` tries the next candidate only if the previous gave `None`
        if let Some(element) = as_element(&name)
            .or_else(|| as_element(without_last))
            .or_else(|| as_element(without_first))
        {
            return element;
        }
        if name.len() <= 2 {
            return first.to_string();
        }
        name.pop(); // the element is more likely at the start than the end
    }
    // nothing but digits: the name itself
    no_symbols
}

/// The van der Waals radius of an element in Angstrom, by upper-case symbol
/// (MDAnalysis: `tables.vdwradii`).
pub(crate) fn vdw_radius(element: &str) -> Option<f64> {
    lookup(VDW_RADII, element)
}

/// Python's `str.title()`: the first letter of each run of letters in upper
/// case, the rest in lower case (`CL` -> `Cl`).
fn title_case(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut previous_is_letter = false;
    for c in text.chars() {
        // `to_lowercase()` yields an iterator because one character can
        // become several in another case; `extend` appends them all.
        if previous_is_letter {
            result.extend(c.to_lowercase());
        } else {
            result.extend(c.to_uppercase());
        }
        previous_is_letter = c.is_alphabetic();
    }
    result
}

/// The standard Jmol colour for an element as `#RRGGBB`, or `""` if the
/// table has none (Python: `MdConverter._get_element_hex_color`).
pub(crate) fn jmol_color(element: &str) -> &'static str {
    lookup(JMOL_COLORS, &title_case(element)).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values from MDAnalysis 2.9.0's guess_atom_element.
    #[test]
    fn guesses_elements_like_mdanalysis() {
        for (name, element) in [
            ("", ""),
            ("H", "H"),
            ("type_27", "T"),
            ("bond", "B"),
            ("CA", "C"),
            ("CAL", "CA"),
            ("ca2+", "CA"),
            ("HB1", "H"),
            ("1HB", "H"),
            ("OW", "O"),
            ("MG2+", "MG"),
            ("SOD", "NA"),
            ("POT", "K"),
            ("Cl-", "CL"),
            ("CLA", "CL"),
            ("FE", "FE"),
            ("zn", "ZN"),
            ("ZN2+", "ZN"),
            ("COM", "C"),
            ("mem", "M"),
            ("hx1", "H"),
            ("ref", "R"),
            ("XNA", "NA"),
            ("NAX", "NA"),
            ("Si", "SI"),
            ("123", "123"),
            ("+1", "1"),
            ("*", ""),
            ("_", "_"),
            ("é", "É"),
        ] {
            assert_eq!(guess_atom_element(name), element, "{name}");
        }
    }

    #[test]
    fn radius_and_colour_tables() {
        assert_eq!(vdw_radius("H"), Some(1.1));
        assert_eq!(vdw_radius("B"), Some(1.92));
        assert_eq!(vdw_radius("CL"), Some(1.75));
        assert_eq!(vdw_radius("Cl"), None);
        assert_eq!(vdw_radius("T"), None);
        assert_eq!(jmol_color("H"), "#FFFFFF");
        assert_eq!(jmol_color("CL"), "#1FF01F");
        assert_eq!(jmol_color("cl"), "#1FF01F");
        assert_eq!(jmol_color("T"), "");
        assert_eq!(jmol_color(""), "");
        assert_eq!(title_case("hello wORLD_x1y"), "Hello World_X1Y");
    }
}
