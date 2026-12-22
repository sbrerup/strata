//! What every crew carries and does, as a table for a spreadsheet.

use crate::materials::stack_limit;
use crate::phases::Audit;
use strata_core::{Result, coords, fail};

const HEADER: &str = "Revision,Crew,Category,Item or action,Quantity,Stack size,Full stacks,Loose items,\
                      Phase,X,Y,Z,Instructions\r\n";

/// Text in quotes. A leading sign would start a formula, so it gets an apostrophe.
fn quote(text: &str) -> String {
    let formula = text.trim_start().starts_with(['=', '+', '-', '@']);
    format!("\"{}{}\"", if formula { "'" } else { "" }, text.replace('"', "\"\""))
}
/// `crews.csv`: items and actions by crew, then every furnishing task.
pub fn crew_inventory(audit: &Audit) -> Result<String> {
    if audit.claims() > 0 && !audit.prioritized {
        fail!("Resolve overlapping work or approve phase order before exporting.");
    }
    if audit.gaps > 0 || audit.missing_tasks > 0 {
        fail!("Assign all blocks and furnishing tasks before exporting.");
    }
    let mut out = HEADER.to_owned();
    let revision = quote(&audit.revision);
    for (crew, materials) in &audit.crews {
        let crew = quote(crew);
        for (item, count) in &materials.inventory {
            let n = stack_limit(item);
            out += &format!(
                "{revision},{crew},Item,{},{count},{n},{},{},,,,,\r\n",
                quote(item),
                count / n,
                count % n
            );
        }
        for (action, count) in &materials.actions {
            out += &format!("{revision},{crew},Action,{},{count},,,,,,,,\r\n", quote(action));
        }
    }
    for t in &audit.tasks {
        out += &format!(
            "{revision},{},{},{},{},,,,{},{},{}\r\n",
            quote(&t.crew),
            quote(t.category),
            quote(&t.item),
            t.quantity,
            quote(&t.phase_name),
            coords(t.at, ","),
            quote(&t.instruction)
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Furnishing;
    use crate::materials::Materials;
    use strata_core::Pos;

    #[test]
    fn rows_and_refusals() {
        assert_eq!(quote("  =1+1"), "\"'  =1+1\"");
        assert_eq!(quote("a \"b\""), "\"a \"\"b\"\"\"");
        let mut materials = Materials::default();
        materials.inventory.insert("minecraft:oak_planks".into(), 130);
        materials.actions.insert("Waterlog after placement".into(), 3);
        let task = Furnishing {
            at: Pos::new(3, 61, 5),
            category: "Stock",
            item: "minecraft:diamond".into(),
            instruction: "minecraft:chest · slot 0".into(),
            quantity: 4,
            crew: "B".into(),
            phase_name: "Furnish".into(),
            ..Furnishing::default()
        };
        let mut audit = Audit {
            revision: "Working draft".into(),
            crews: [("A".to_owned(), materials)].into(),
            tasks: vec![task],
            ..Audit::default()
        };
        let text = crew_inventory(&audit).unwrap();
        assert_eq!(
            text.split("\r\n").collect::<Vec<_>>(),
            [
                "Revision,Crew,Category,Item or action,Quantity,Stack size,Full stacks,Loose items,Phase,X,Y,Z,Instructions",
                "\"Working draft\",\"A\",Item,\"minecraft:oak_planks\",130,64,2,2,,,,,",
                "\"Working draft\",\"A\",Action,\"Waterlog after placement\",3,,,,,,,,",
                "\"Working draft\",\"B\",\"Stock\",\"minecraft:diamond\",4,,,,\"Furnish\",3,61,5,\"minecraft:chest · slot 0\"",
                "",
            ]
        );
        assert!(text.lines().all(|l| l.matches(',').count() == 12));
        audit.duplicates = 1;
        assert!(crew_inventory(&audit).is_err());
        audit.prioritized = true;
        assert!(crew_inventory(&audit).is_ok());
        audit.missing_tasks = 1;
        assert!(crew_inventory(&audit).is_err());
    }
}
