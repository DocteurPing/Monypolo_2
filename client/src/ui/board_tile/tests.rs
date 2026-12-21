use super::*;
use shared::maps::map1::MAP1;

#[test]
fn names_are_only_shortened_when_they_are_too_long() {
    let name = |index: usize| short_name(&MAP1[index]);
    assert_eq!(name(37), "Park Place");
    assert_eq!(name(39), "Boardwalk");
    assert_eq!(name(1), "Mediterranean");
    assert_eq!(name(32), "N. Carolina");
    assert_eq!(name(12), "Electric Co.");
    assert_eq!(name(15), "Pennsylvania RR");
}

#[test]
fn every_name_is_legible_on_its_tile() {
    for tile in MAP1.iter() {
        let name = short_name(tile);
        let size = LABEL_WIDTH / fonts::em_width(&name);
        assert!(
            size >= SMALLEST_LABEL_SIZE,
            "{name} would have a size of {size}"
        );
    }
}

#[test]
fn initials_are_upper_case() {
    assert_eq!(initial("ann"), "A");
    assert_eq!(initial("émile"), "É");
    assert_eq!(initial(""), "");
}
