use protocol::{CAPTURE_PARAMS, DEVICE_PARAMS, ParamDef, ParamKind};

const SPEC: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../spec/v2/CONFIG_PARAMS.md"
));

/// Parameter number of `CONFIRM`, which is a flag of a request and not a setting.
const CONFIRM_ID: u8 = 0x7F;

/// The two configure domains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Domain {
    Capture,
    Device,
}

/// One table row of `CONFIG_PARAMS.md`.
#[derive(Debug)]
struct SpecRow {
    domain: Domain,

    /// The `###` heading above the row (`Global` or `Per camera`); empty in the
    /// device domain.
    subsection: String,

    id: u8,
    name: String,

    /// The When cell (capture) or the Target cell (device).
    when_or_target: String,

    range: String,
    default: String,
}

/// Every table row of the spec, in document order.
fn spec_rows() -> Vec<SpecRow> {
    let mut rows = Vec::new();
    let mut domain = Domain::Capture;
    let mut subsection = String::new();

    for line in SPEC.lines() {
        // The heading carries the command name after the domain name.
        if line.starts_with("## Device domain") {
            domain = Domain::Device;
            subsection.clear();
        } else if let Some(heading) = line.strip_prefix("### ") {
            subsection = heading.to_owned();
        }

        if !line.starts_with("| `0x") {
            continue;
        }

        // Cells: an empty one before the first `|`, the six columns, and an
        // empty one after the last.
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();

        rows.push(SpecRow {
            domain,
            subsection: subsection.clone(),
            id: u8::from_str_radix(cells[1].trim_matches('`').trim_start_matches("0x"), 16)
                .expect("parameter number"),
            name: cells[2].trim_matches('`').to_owned(),
            when_or_target: cells[3].to_owned(),
            range: cells[4].to_owned(),
            default: cells[5].to_owned(),
        });
    }

    rows
}

/// The table of a domain.
fn table(domain: Domain) -> &'static [ParamDef] {
    match domain {
        Domain::Capture => CAPTURE_PARAMS,
        Domain::Device => DEVICE_PARAMS,
    }
}

/// The table entry of parameter `id` in a domain.
fn def_of(domain: Domain, id: u8) -> &'static ParamDef {
    table(domain)
        .iter()
        .find(|def| def.id == id)
        .unwrap_or_else(|| panic!("no table entry for {id:#04x}"))
}

/// The number at the start of a cell. `−` (U+2212) or `-` marks a negative
/// value, `,` separates thousands, and any text after the digits is ignored.
fn leading_number(cell: &str) -> Option<i32> {
    let cell = cell.trim();
    let (sign, rest) = match cell.strip_prefix('−').or_else(|| cell.strip_prefix('-')) {
        Some(rest) => (-1, rest),
        None => (1, cell),
    };

    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .filter(|c| *c != ',')
        .collect();

    digits.parse::<i32>().ok().map(|n| sign * n)
}

/// The minimum and maximum of a range cell: `a–b` with an en dash, or `a to b`.
/// The `bitmask ` prefix of `LOG_FORWARD` is dropped, so its numbers parse as
/// a range.
fn parse_range(cell: &str) -> Option<(i32, i32)> {
    let cell = cell.trim();
    let cell = cell.strip_prefix("bitmask ").unwrap_or(cell);

    let (low, high) = match cell.split_once('–') {
        Some(parts) => parts,
        None => cell.split_once(" to ")?,
    };

    Some((leading_number(low)?, leading_number(high)?))
}

#[test]
fn every_spec_row_has_a_table_entry_and_back() {
    // Property: per domain, the spec and the table list the same (number, name)
    // pairs. CONFIRM is a spec row that is not a table entry.
    let rows = spec_rows();

    for domain in [Domain::Capture, Domain::Device] {
        let mut from_spec: Vec<(u8, String)> = rows
            .iter()
            .filter(|row| row.domain == domain && row.id != CONFIRM_ID)
            .map(|row| (row.id, row.name.clone()))
            .collect();
        let mut from_table: Vec<(u8, String)> = table(domain)
            .iter()
            .map(|def| (def.id, def.name.to_owned()))
            .collect();

        // Sorted, so the order of the two tables does not matter.
        from_spec.sort();
        from_table.sort();

        assert_eq!(from_table, from_spec, "{domain:?} domain");
    }
}

#[test]
fn when_matches_the_spec() {
    // Property: the When column (capture) and the Target column (device) agree
    // with the flags and kinds of the table.
    for row in spec_rows() {
        // CONFIRM is not in the table.
        if row.id == CONFIRM_ID {
            continue;
        }

        let def = def_of(row.domain, row.id);

        match row.domain {
            Domain::Capture => {
                let (stopped, read_only) = match row.when_or_target.as_str() {
                    "stopped" => (true, false),
                    "R/O" => (false, true),
                    "live" => (false, false),
                    other => panic!("{}: unknown When {other:?}", row.name),
                };

                assert_eq!(def.stopped, stopped, "{} stopped", row.name);
                assert_eq!(def.read_only, read_only, "{} read-only", row.name);

                // The subsection decides the kind: `### Global` or `### Per camera`.
                let kind = match row.subsection.as_str() {
                    "Global" => ParamKind::Global,
                    "Per camera" => ParamKind::Camera,
                    other => panic!("{}: unknown subsection {other:?}", row.name),
                };

                assert_eq!(def.kind, kind, "{} kind", row.name);
            }
            Domain::Device => {
                let kind = match row.when_or_target.as_str() {
                    "global" => ParamKind::Global,
                    "string" => ParamKind::Text,
                    other => panic!("{}: unknown Target {other:?}", row.name),
                };

                assert_eq!(def.kind, kind, "{} kind", row.name);
            }
        }
    }
}

#[test]
fn ranges_and_defaults_match_the_spec() {
    // Property: min, max and default of every numeric row equal the range and
    // default that the spec gives.
    for row in spec_rows() {
        let skipped = match row.name.as_str() {
            // CONFIRM is not a setting and has no table entry.
            _ if row.id == CONFIRM_ID => true,
            // The range depends on ROI_SCALE, so it is checked apart.
            "ROI_X" | "ROI_Y" => true,
            // The valid values are the list 0, 50 and 60, not a range.
            "ANTI_BANDING" => true,
            // RAW_REG packs a register access into the value and has no range.
            "RAW_REG" => true,
            // DEVICE_NAME is a string.
            "DEVICE_NAME" => true,
            // Read-only rows have no range or default.
            _ => row.when_or_target == "R/O",
        };
        if skipped {
            continue;
        }

        let (low, high) = parse_range(&row.range)
            .unwrap_or_else(|| panic!("{}: range {:?} is not a range", row.name, row.range));
        let default = leading_number(&row.default)
            .unwrap_or_else(|| panic!("{}: default {:?} is not a number", row.name, row.default));

        let def = def_of(row.domain, row.id);

        assert_eq!((def.min, def.max), (low, high), "{} range", row.name);
        assert_eq!(def.default, default, "{} default", row.name);
    }
}
