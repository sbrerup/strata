#include "world.h"
#include <iostream>

// Strata mirrors complete assemblies. The game's single-block mirror sometimes
// keeps handedness on stairs or double chests. Accept only the geometric swap.
static bool assemblyMirror(QString source, QString expected, QString actual) {
    auto kind = base(source);
    QString key;
    if (kind.endsWith("_stairs"))
        key = "shape";
    else if (kind == "minecraft:chest" || kind.endsWith("_chest"))
        key = "type";
    else
        return false;
    auto handed = properties(source).value(key);
    if (handed.endsWith("left"))
        handed.replace("left", "right");
    else if (handed.endsWith("right"))
        handed.replace("right", "left");
    else
        return false;
    auto props = properties(expected);
    props[key] = handed;
    return state(expected, props) == actual;
}

int stateOracle() {
    int states = 0, defaults = 0, exceptions = 0, errors = 0;
    auto compare = [&](const QString &input, const QStringList &row, bool bare) {
        for (auto op : {Transform::Rotate, Transform::MirrorX, Transform::MirrorZ}) {
            const auto &expected = row[1 + int(op)];
            const auto &actual = nameOf(resolvedState(transformState(block(input), op)));
            if (actual == expected)
                continue;
            if (!bare && op != Transform::Rotate && assemblyMirror(input, expected, actual)) {
                ++exceptions;
                continue;
            }
            if (++errors <= 10) {
                const char *names[] = {"rotate", "mirror X", "mirror Z"};
                std::cerr << names[int(op)] << " " << input.toStdString() << "\n  expected "
                          << expected.toStdString() << "\n  got " << actual.toStdString() << '\n';
            }
        }
    };
    QTextStream in(stdin);
    QString line;
    while (in.readLineInto(&line)) {
        const auto row = line.split('\t');
        if (row.size() != 5) {
            std::cerr << "Malformed Java oracle row " << states + 1 << '\n';
            return 1;
        }
        compare(row[0], row, false);
        ++states;
        if (row[4] == "1") {
            compare(base(row[0]), row, true);
            ++defaults;
        }
    }
    std::cout << "Checked 90-degree rotation and both mirrors for " << states << " Java 26.3 states and "
              << defaults << " bare catalog IDs. " << exceptions << " geometric mirror exceptions, " << errors
              << " errors.\n";
    if (states != 35708 || defaults != 1282) {
        std::cerr << "Incomplete oracle data. Expected 35,708 states and 1,282 catalog IDs.\n";
        return 1;
    }
    return errors ? 1 : 0;
}
