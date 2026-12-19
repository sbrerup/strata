#include "mix.h"
#include "editor.h"

namespace {
// A material mix samples individual cells. Restrict it to materials that
// cannot create or split a pair, even when only one half is selected.
bool pairedBlock(Id id) {
    const auto options = stateOptions(id);
    if (options.contains("part") || options.value("half").toArray().contains("lower"))
        return true; // Beds, doors and tall plants. Stairs use bottom/top.
    return options.value("type").toArray().contains("left") && stateDefaults(id).value("type") != "single";
}

quint64 sampleAt(Pos p, quint32 seed) {
    // SplitMix64 finalizer per coordinate. Chunk order and selection size never affect the sample.
    quint64 h = quint64(seed) << 32;
    for (int n : {p.x, p.y, p.z}) {
        h += 0x9e3779b97f4a7c15ULL + quint32(n);
        h = (h ^ (h >> 30)) * 0xbf58476d1ce4e5b9ULL;
        h = (h ^ (h >> 27)) * 0x94d049bb133111ebULL;
        h ^= h >> 31;
    }
    return h;
}
} // namespace

MixResult runMix(World &w, Box area, const MaterialMix &mix, bool apply) {
    MixResult result;
    std::array<quint64, 9> ends;
    quint64 total = 0;
    for (int i = 0; i < 9; ++i) {
        if (mix.weights[i] < 0 || (mix.weights[i] && !mix.items[i]))
            fail("Choose occupied materials with nonnegative weights.");
        if (mix.weights[i] && pairedBlock(mix.items[i]))
            fail(pretty(mix.items[i]) + " needs a matching half. Choose a single-block material.");
        ends[i] = total += mix.weights[i];
    }
    if (!total)
        fail("Give at least one hotbar material a weight.");

    enum Input { Filtered, Protected, Eligible };
    QHash<Id, Input> inputs;
    QHash<quint32, Id> replacements;
    auto source = base(nameOf(mix.source));
    w.visit(area, [&](Pos p, Id old) {
        auto it = inputs.constFind(old);
        if (it == inputs.cend()) {
            bool matches = !mix.source || base(nameOf(old)) == source;
            it = inputs.insert(old, !matches ? Filtered : pairedBlock(old) ? Protected : Eligible);
        }
        if (it.value() == Filtered)
            return;
        if (it.value() == Protected || w.tile(p)) {
            ++result.protectedCells;
            return;
        }
        auto roll = sampleAt(p, mix.seed) % total;
        auto i = std::upper_bound(ends.begin(), ends.end(), roll) - ends.begin();
        ++result.counts[i];
        Id target = mix.items[i];
        auto key = (quint32(old) << 16) | target;
        auto &next = replacements[key];
        if (!next)
            next = base(nameOf(old)) == base(nameOf(target)) ? old : replaceState(old, target);
        if (next != old) {
            ++result.changed;
            if (apply)
                w.put(p, next);
        }
    });
    return result;
}

void showMix(Editor &e) {
    if (!e.w.selection) {
        e.notify("Select a region first  ·  V");
        return;
    }
    const auto area = *e.w.selection;
    QSet<Id> used;
    e.w.visit(area, [&](Pos, Id id) { used.insert(id); });
    if (used.empty()) {
        e.notify("No blocks in this selection");
        return;
    }
    QDialog d(&e);
    d.setObjectName("mixDialog");
    d.setWindowTitle("Material mix");
    d.setMinimumWidth(530);
    auto layout = new QVBoxLayout(&d);
    layout->setContentsMargins(18, 16, 18, 16);
    layout->setSpacing(10);
    auto top = new QHBoxLayout;
    layout->addLayout(top);
    top->addWidget(new QLabel("Source"));
    auto source = new QComboBox;
    source->setObjectName("mixSource");
    source->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
    source->addItem("All occupied blocks", 0);
    QMap<QString, Id> sources;
    for (Id id : used)
        sources.insert(base(nameOf(id)), id);
    for (auto [name, id] : sources.asKeyValueRange())
        source->addItem(e.assets.icon(id), name, id);
    top->addWidget(source, 1);
    top->addWidget(new QLabel("Seed"));
    auto seed = new QSpinBox;
    seed->setObjectName("mixSeed");
    seed->setRange(0, 99999999);
    seed->setValue(1);
    seed->setKeyboardTracking(e.w.count < 100000);
    top->addWidget(seed);
    auto shuffle = new QPushButton("Shuffle");
    shuffle->setAutoDefault(false);
    QObject::connect(shuffle, &QPushButton::clicked, &d,
                     [seed] { seed->setValue(QRandomGenerator::global()->bounded(seed->maximum() + 1)); });
    top->addWidget(shuffle);

    MaterialMix mix;
    auto grid = new QGridLayout;
    grid->setColumnStretch(2, 1);
    grid->setHorizontalSpacing(12);
    grid->setVerticalSpacing(4);
    layout->addLayout(grid);
    grid->addWidget(new QLabel("Hotbar"), 0, 0, 1, 3);
    grid->addWidget(new QLabel("Weight"), 0, 3, Qt::AlignCenter);
    grid->addWidget(new QLabel("Blocks"), 0, 4, Qt::AlignRight);
    QSpinBox *weights[9];
    QLabel *counts[9];
    for (int i = 0; i < 9; ++i) {
        Id id = mix.items[i] = e.hotbar->items.value(i);
        bool paired = pairedBlock(id);
        grid->addWidget(new QLabel(QString::number(i + 1)), i + 1, 0);
        auto icon = new QLabel;
        if (id)
            icon->setPixmap(e.assets.icon(id).scaled(28, 28, Qt::KeepAspectRatio, Qt::SmoothTransformation));
        grid->addWidget(icon, i + 1, 1);
        auto label = new QLabel(pretty(id));
        label->setToolTip(nameOf(id));
        grid->addWidget(label, i + 1, 2);
        auto weight = weights[i] = new QSpinBox;
        weight->setObjectName("mixWeight" + QString::number(i + 1));
        weight->setRange(0, 999);
        weight->setSpecialValueText(paired ? "Paired" : "Off");
        weight->setAlignment(Qt::AlignCenter);
        weight->setValue(id && !paired && i == e.slot ? 1 : 0);
        weight->setEnabled(id && !paired);
        if (paired)
            weight->setToolTip("Material mix cannot place paired blocks.");
        weight->setKeyboardTracking(e.w.count < 100000);
        grid->addWidget(weight, i + 1, 3);
        counts[i] = new QLabel;
        counts[i]->setAlignment(Qt::AlignRight | Qt::AlignVCenter);
        counts[i]->setMinimumWidth(78);
        grid->addWidget(counts[i], i + 1, 4, Qt::AlignRight);
    }
    auto hint =
        new QLabel("Weights of 3 and 1 give about 75% and 25%. A seed repeats the pattern at the "
                   "same coordinates. Mix preserves compatible states and skips air, block entities "
                   "and paired blocks. Doors, beds, tall plants and double chests cannot be targets.");
    hint->setObjectName("tiny");
    hint->setWordWrap(true);
    layout->addWidget(hint);
    auto bottom = new QHBoxLayout;
    layout->addLayout(bottom);
    auto summary = new QLabel;
    summary->setWordWrap(true);
    bottom->addWidget(summary, 1);
    auto cancel = new QPushButton("Cancel");
    auto ok = new QPushButton("Apply mix");
    ok->setObjectName("export");
    ok->setDefault(true);
    bottom->addWidget(cancel);
    bottom->addWidget(ok);
    QObject::connect(cancel, &QPushButton::clicked, &d, &QDialog::reject);
    QObject::connect(ok, &QPushButton::clicked, &d, &QDialog::accept);
    auto preview = [&] {
        ok->setEnabled(false);
        mix.source = source->currentData().toUInt();
        mix.seed = seed->value();
        for (int i = 0; i < 9; ++i)
            mix.weights[i] = weights[i]->value();
        try {
            const auto result = runMix(e.w, area, mix);
            const QLocale numbers(QLocale::English);
            for (int i = 0; i < 9; ++i)
                counts[i]->setText(mix.weights[i] ? numbers.toString(result.counts[i]) : "—");
            summary->setText(numbers.toString(result.changed) +
                             (result.changed == 1 ? " change" : " changes") + " in selection" +
                             (result.protectedCells
                                  ? "  ·  " + numbers.toString(result.protectedCells) + " protected"
                                  : QString()));
            ok->setEnabled(result.changed > 0);
        } catch (const std::exception &ex) {
            for (auto label : counts)
                label->clear();
            summary->setText(ex.what());
        }
    };
    QObject::connect(seed, &QSpinBox::valueChanged, &d, preview);
    QObject::connect(source, &QComboBox::currentIndexChanged, &d, preview);
    for (auto weight : weights)
        QObject::connect(weight, &QSpinBox::valueChanged, &d, preview);
    preview();
    if (d.exec() && ok->isEnabled())
        e.apply("Material mix", [&] { runMix(e.w, area, mix, true); });
}
