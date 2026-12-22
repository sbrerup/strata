#include "assistlive.h"
#include "assistplanner.h"
#include "assistread.h"
#include "assistschema.h"
#include "metadata.h"
#include "parts.h"
#include "revisions.h"
#include "site.h"
#include <iostream>

namespace {
using namespace assist;
using Object = QJsonObject;
using Array = QJsonArray;
QByteArray compact(const Object &value) {
    return QJsonDocument(value).toJson(QJsonDocument::Compact);
}

Object help(const QString &name) {
    if (name == "export")
        return {{"usage", "strata --agent [input] [--draft @plan.json] export bp|litematic [--checks "
                          "@batch.json] [--png preview.png]"},
                {"review", "Verifies a full independent design in memory. Review clear_cells, standalone "
                           "findings, warnings and any draft. The survey and project links stay in Strata."},
                {"save", "With approval, repeat with --approve REVIEW_TOKEN --output new.FORMAT. Omit --png. "
                         "For site changes or installed objects use the editor."}};
    if (name == "diff")
        return {{"usage", "strata --agent [before] [--draft @plan.json] diff after.strata"},
                {"same_design", "Compares block states and data, clear cells, objects and part layout. "
                                "Metadata and internal part IDs are reported separately."},
                {"limits", "Up to 64 transitions and eight sample locations. File inputs only."}};
    if (name == "editor")
        return {{"use", "Put --editor in place of a file to work on the project open in Strata. With several "
                        "windows open this is the one used last."},
                {"inspect", "strata --agent --editor inspect_project '{\"summary\":true}'"},
                {"see", "strata --agent --editor render_view '{\"viewport\":true}' --png view.png"},
                {"pick", "strata --agent --editor read_region "
                         "'{\"view_id\":\"ID\",\"pixels\":[[30,50]]}'"},
                {"claude_setup", editorClaudeSetup()},
                {"codex_setup", editorCodexSetup()},
                {"mcp_config", editorMcpConfig()},
                {"snapshot", "Pass inspect_project's snapshot_id to preview_changes to require that state."},
                {"review", "The builder reviews in Assist. Match editor.last_review.proposal_id to the "
                           "draft and check outcome, revised and current_revision."}};
    if (name == "blocks")
        return toolInfo("lookup_blocks");
    if (!name.isEmpty()) {
        auto info = toolInfo(name, false, name == "preview_changes");
        if (!info.isEmpty())
            return info;
        return schema::operation(name);
    }
    Array tools;
    for (auto item : agentTools())
        if (item.toObject()["name"] != "apply_proposal")
            tools.append(item.toObject()["name"]);
    return {
        {"usage", "strata --agent [input.strata | input.bp | input.litematic | --editor] "
                  "[tool | operation] [JSON | @file | -]"},
        {"help", "help NAME [NAME ...] for schemas. See help editor for the project open in Strata."},
        {"diff", "[--draft @plan.json] diff saved.strata checks a copy."},
        {"export", "[--draft @plan.json] export bp|litematic. See help export."},
        {"batch", "blocks ID [ID ...] for 32 lookups. batch {queries:[{tool,...fields}]} for 16 reads. "
                  "Use --checks @batch.json with previews."},
        {"tools", tools},
        {"operations", Array::fromStringList(schema::operations())},
        {"coordinates", "Inclusive [[x,y,z],[x,y,z]], Y up, north -Z. Scope by area or part."},
        {"review",
         "Preview an operation, @plan.json or ask \"offline command\". Add --png new.png. "
         "Inspect or refine via --draft @plan.json. Open with strata --review plan.json [input.strata]."},
        {"save",
         "After explicit approval repeat the preview with --approve REVIEW_TOKEN --output new.strata."},
        {"examples",
         Array{"strata --agent 'examples/Gabled Cottage.strata' read_region '{\"part\":\"Roof profile\"}'",
               "strata --agent generate '{\"kind\":\"tower\"}' --png tower.png"}}};
}

// Multiple help topics share the same vocabulary and rarely need every
// repeated bound. Derive a compact signature from the actual tool schemas.
QString signature(const Object &field) {
    if (field.contains("enum")) {
        QStringList items;
        for (auto item : field["enum"].toArray())
            items << item.toVariant().toString();
        return items.join("|");
    }
    const auto type = field["type"].toString();
    if (type == "array") {
        if (field == schema::coordinate())
            return "xyz";
        if (field == schema::region()["area"].toObject())
            return "[xyz,xyz]";
        return "[" + signature(field["items"].toObject()) + "]";
    }
    if (type == "integer" || type == "number")
        return QString("%1..%2").arg(field["minimum"].toInt()).arg(field["maximum"].toInt()) +
               (type == "number" ? " by 0.5" : "");
    return type;
}
Object topics(const QStringList &names) {
    Object output;
    for (auto name : names) {
        const auto topic = help(name);
        if (name == "editor" || name == "diff" || name == "export") {
            output[name] = topic;
            continue;
        }
        auto schema = topic["inputSchema"].isObject() ? topic["inputSchema"].toObject() : topic;
        const auto properties = schema["properties"].toObject();
        Object fields;
        for (auto [key, value] : properties.asKeyValueRange())
            if (key != "op" || topic.contains("inputSchema"))
                fields[key.toString()] = signature(value.toObject());
        auto required = schema["required"].toArray();
        if (!topic.contains("inputSchema") && required.contains("op"))
            required.removeFirst();
        Object entry{{"use", topic["description"]}, {"fields", fields}};
        if (!required.isEmpty())
            entry["required"] = required;
        output[name] = entry;
    }
    return output;
}

Object parse(const QString &value) {
    if (value.isEmpty())
        return {};
    QByteArray bytes;
    if (value == "-") {
        // QFile reports the end of a pipe as an error on Windows.
        bytes.resize(maxRequest + 1);
        bytes.truncate(std::fread(bytes.data(), 1, bytes.size(), stdin));
        if (std::ferror(stdin))
            fail("Cannot read stdin.");
    } else if (value.startsWith('@')) {
        QFile file(value.mid(1));
        if (!QFileInfo(file).isFile() || !file.open(QIODevice::ReadOnly))
            fail("Choose a readable JSON file.");
        bytes = file.read(maxRequest + 1);
        if (file.error() != QFileDevice::NoError)
            fail("Cannot read JSON input. " + file.errorString());
    } else
        bytes = value.toUtf8();
    if (bytes.size() > maxRequest)
        fail("JSON exceeds one MiB.");
    bytes = utf8(bytes);
    QJsonParseError error;
    auto doc = QJsonDocument::fromJson(bytes, &error);
    if (doc.isNull()) {
        auto reason = QString("Invalid JSON at byte %1: %2").arg(error.offset).arg(error.errorString());
#ifdef Q_OS_WIN
        // Windows PowerShell drops the double quotes inside an argument.
        if (value.size() > 2 && value.startsWith('{') && !value.contains('"'))
            reason += ". Windows PowerShell removes double quotes from arguments. Write \\\" for each one, "
                      "use @file, or pipe the JSON to -";
#endif
        fail(reason);
    }
    if (!doc.isObject())
        fail("Supply one JSON object. Use {\"steps\":[...]} for a multi-step plan.");
    return doc.object();
}

// Independent CLI invocations cannot share the MCP process's random draft ID.
// Bind review to the exact input bytes, normalized steps, report and resulting
// block positions/states. Replaying a generator creates fresh internal part UIDs.
QString reviewToken(const QByteArray &inputDigest, const Preview &draft) {
    QCryptographicHash hash(QCryptographicHash::Sha256);
    const auto &model = draft.model;
    const auto &baseline = draft.baseline;
    QByteArray header;
    QDataStream stream(&header, QIODevice::WriteOnly);
    stream << QByteArray("Strata review v1") << inputDigest << compact(draft.plan) << compact(draft.report);
    // Include native part relationships and placement masks. Generated UUIDs
    // identify objects within one project and legitimately vary on replay.
    stream << qint32(model.parts.size());
    for (const auto &part : model.parts) {
        Tag entry = metadata::box(part.source);
        entry["Name"] = part.name;
        auto &copies = entry["Copies"] = Tag::array();
        for (auto p : part.copies)
            copies.list.push_back(metadata::point(p));
        writePartFields(entry, part);
        entry.fields.erase("UID");
        stream << encode(entry);
    }
    stream << qint32(model.intent.regions.size());
    for (const auto &region : model.intent.regions)
        stream << region.name << coords(region.area.lo) << coords(region.area.hi) << region.mask;
    stream << (model.entities == baseline.entities ? QByteArray{} : encode(model.entities));
    hash.addData(header);
    QHash<Id, QByteArray> ids;
    for (const auto &diff : draft.sections) {
        const auto key = diff.key;
        QByteArray cells;
        QDataStream out(&cells, QIODevice::WriteOnly);
        out << qint32(key.x) << qint32(key.y) << qint32(key.z);
        auto it = model.chunks.find(key);
        out << qint32(it == model.chunks.end() ? 0 : it->second->count);
        if (it != model.chunks.end()) {
            const auto &chunk = *it->second;
            for (int i = 0; i < 4096; ++i) {
                auto id = chunk.cells[i];
                if (!id)
                    continue;
                if (!ids.contains(id))
                    ids[id] = nameOf(id).toUtf8();
                out << quint16(i) << ids.value(id);
            }
            out << qint32(chunk.tiles.size());
            for (const auto &[index, tile] : chunk.tiles)
                out << quint16(index) << encode(tile);
        }
        hash.addData(cells);
    }
    return QString::fromLatin1(hash.result().toHex().left(32));
}

QString prepareDraft(AgentSession &session, const QString &value) {
    auto plan = unwrapPlan(parse(value));
    schema::validate(plan, toolInfo("preview_changes")["inputSchema"].toObject());
    plan.remove("views");
    plan.remove("compare");
    plan.remove("queries");
    plan["sample_limit"] = 0;
    session.call("preview_changes", plan);
    if (!session.draft)
        fail("Use an editable plan with --draft.");
    return session.proposalId;
}

void removeSessionFields(Object &result) {
    result.remove("pending_proposal_id");
    result.remove("reviewed");
    if (result.contains("results")) {
        Array cleaned;
        for (auto item : result["results"].toArray()) {
            auto data = item.toObject();
            data.remove("pending_proposal_id");
            data.remove("reviewed");
            cleaned.append(data);
        }
        result["results"] = cleaned;
    }
}

Object checks(const QString &input) {
    const auto batch = parse(input);
    if (batch.size() != 1 || !batch.contains("queries"))
        fail("Use --checks with one batch object containing only queries.");
    return batch;
}

Object exportDesign(const QString &input, const QString &format, const QMap<QString, QString> &options) {
    const bool save = options.contains("--approve");
    if ((format != "bp" && format != "litematic") || options.contains("--editor"))
        fail("Use export bp or export litematic with a file or --draft. See --agent help export.");
    if (save && options.contains("--png"))
        fail("Omit --png when approving an export.");
    if (save != options.contains("--output"))
        fail("To export, repeat with --approve REVIEW_TOKEN and --output new." + format + ".");
    auto output = save ? newOutput(options.value("--output"), format) : QString{};
    const auto png = options.contains("--png") ? newOutput(options.value("--png"), "png") : QString{};
    AgentSession session;
    QByteArray digest;
    if (!input.isEmpty())
        session.openFile(input, &digest);
    if (options.contains("--draft"))
        prepareDraft(session, options.value("--draft"));
    const auto &model = session.draft ? session.draft->model : session.world;
    const auto area = deliveryBounds(model);
    if (!area.valid())
        fail("Nothing to export. Supply a build or --draft @plan.json.");
    Object result;
    if (options.contains("--checks")) {
        auto batch = checks(options.value("--checks"));
        if (session.draft)
            batch["proposal_id"] = session.proposalId;
        result = session.call("batch", batch);
        removeSessionFields(result);
    }
    // Both paths use the editor's encoders. Check the exact bytes that would
    // be published, including empty cells, tile contents and object identities.
    QStringList imageWarnings;
    const auto image = exportPreview(model, area, imageWarnings);
    if (!png.isEmpty() && image.isNull())
        fail("No visible preview. Omit --png to review the export report. " + imageWarnings.join(" "));
    const auto data = buildBytes(model, format, area, image);
    const auto opened = loadBuildBytes(data);
    const auto diff = compareDesigns(model, opened);
    if (diff.added || diff.removed || diff.updated || diff.changedIntent || diff.objects)
        fail("The exported design changed on reimport. Review the project in Strata. " + diff.summary());
    const auto clears = clearCount(model, area);
    auto standalone = check(opened, area, true, true);
    Array warnings = Array::fromStringList(imageWarnings);
    if (clears)
        warnings.append(QString("Placement can remove existing blocks in %1 empty cells. Verify the origin.")
                            .arg(clears));
    if (siteContext(model))
        warnings.append("Full design without terrain. Use the editor for site changes or installed objects.");
    if (!model.parts.isEmpty())
        warnings.append("Part links are omitted. Keep the native project for editing.");
    if (!model.author.isEmpty() || !model.description.isEmpty())
        warnings.append("Project author and description are included.");
    if (standalone["issues"].toInt())
        warnings.append("Review the standalone findings before delivery.");
    Object delivery{{"format", format},
                    {"title", model.title},
                    {"bounds", bounds(area)},
                    {"blocks", model.count},
                    {"clear_cells", clears},
                    {"objects", qint64(model.entities.list.size())},
                    {"standalone", standalone},
                    {"roundtrip_verified", true},
                    {"thumbnail", !image.isNull()},
                    {"warnings", warnings}};
    // Litematica timestamps may differ across runs. Bind the format, source,
    // verified contents and report instead of a wall-clock creation time.
    QByteArray basis;
    QDataStream out(&basis, QIODevice::WriteOnly);
    out << QByteArray("Strata export v1") << digest << compact(delivery)
        << (session.draft ? reviewToken(digest, *session.draft) : QString{});
    if (!image.isNull())
        out << QCryptographicHash::hash(QByteArrayView(image.constBits(), image.sizeInBytes()),
                                        QCryptographicHash::Sha256);
    const auto token =
        QString::fromLatin1(QCryptographicHash::hash(basis, QCryptographicHash::Sha256).toHex().left(32));
    result["export"] = delivery;
    if (save) {
        if (options.value("--approve") != token)
            fail("Review token mismatch. Preview this input, plan and export format again.");
        writeNew(output, data);
        result["saved"] = true;
        result["file"] = QFileInfo(output).fileName();
    } else {
        if (!png.isEmpty()) {
            QByteArray bytes;
            QBuffer buffer(&bytes);
            if (!buffer.open(QIODevice::WriteOnly) || !image.save(&buffer, "PNG"))
                fail("Unable to encode the export preview.");
            writeNew(png, bytes);
            result["png"] = png;
        }
        if (session.draft) {
            result["plan"] = session.draft->plan;
            result["report"] = session.draft->report;
        }
        result["review_token"] = token;
    }
    return result;
}

Object run(QStringList args) {
    if (args.empty() || args.first() == "help" || args.first() == "--help")
        return args.size() > 2 ? topics(args.mid(1)) : help(args.value(1));
    QMap<QString, QString> options;
    QStringList positional;
    for (int i = 0; i < args.size(); ++i) {
        auto arg = args.at(i);
        if (!arg.startsWith("--")) {
            positional << arg;
            continue;
        }
        if (arg == "--editor") {
            options[arg] = {};
            continue;
        }
        if (!QStringList{"--png", "--approve", "--output", "--draft", "--checks"}.contains(arg) ||
            options.contains(arg) || ++i >= args.size() || args.at(i).isEmpty())
            fail("Invalid or missing option. Run strata --agent help.");
        options[arg] = args.at(i);
    }
    const bool live = options.contains("--editor");
    if (live && (options.contains("--draft") || options.contains("--approve") ||
                 options.contains("--output") || isBuildPath(positional.value(0))))
        fail("--editor cannot use a project path, --draft, --approve or --output.");
    const auto input = isBuildPath(positional.value(0)) ? positional.takeFirst() : QString{};
    if (positional.value(0) == "blocks") {
        const auto queries = Array::fromStringList(positional.mid(1));
        positional = {"lookup_blocks", QString::fromUtf8(compact({{"queries", queries}}))};
    }
    if (positional.size() > 2)
        fail("Run strata --agent help for usage.");
    if (positional.size() == 1 && (positional.first().startsWith('@') || positional.first() == "-" ||
                                   positional.first().trimmed().startsWith('{')))
        positional.prepend("preview_changes");
    auto name = positional.value(0, "inspect_project");
    if (name == "export")
        return exportDesign(input, positional.value(1), options);
    AgentSession session;
    if (name == "diff") {
        if (positional.size() != 2 || (!options.isEmpty() && options.keys() != QStringList{"--draft"}))
            fail("Use strata --agent [input] [--draft @plan.json] diff saved.strata for file comparison.");
        if (!input.isEmpty())
            session.openFile(input);
        if (options.contains("--draft"))
            prepareDraft(session, options.value("--draft"));
        return designDiff(session.draft ? session.draft->model : session.world,
                          agentInput(positional.last()));
    }
    auto arguments = name == "ask" ? Object{{"prompt", positional.value(1)}} : parse(positional.value(1));
    if (name == "ask")
        name = "preview_changes";
    if (schema::operations().contains(name)) {
        if (arguments.contains("op"))
            fail("The command already specifies the operation.");
        arguments["op"] = name;
        if (name == "check" || name == "route") {
            arguments.remove("op");
            name = name == "route" ? "trace_route" : "check_build";
        } else {
            arguments = {{"steps", Array{arguments}}};
            name = "preview_changes";
        }
    }
    if (!live && (name == "generate_structure" || name == "modify_component")) {
        schema::validate(arguments, toolInfo(name)["inputSchema"].toObject());
        if (name == "generate_structure")
            arguments["op"] = "generate";
        arguments = {{"steps", Array{arguments}}};
        name = "preview_changes";
    }
    const bool editing = name == "preview_changes";
    if (editing)
        arguments = unwrapPlan(arguments);
    if (options.contains("--checks")) {
        if (!editing || arguments.contains("queries"))
            fail("Use --checks with a preview and one batch object containing only queries.");
        arguments["queries"] = checks(options.value("--checks")).value("queries");
    }
    if (!live && (name == "apply_proposal" || arguments.contains("proposal_id")))
        fail("A file command runs once. Use --draft to inspect a plan or --approve and --output to save a "
             "reviewed preview.");
    QByteArray digest;
    if (!input.isEmpty())
        session.openFile(input, editing ? &digest : nullptr);
    if (options.contains("--draft")) {
        if (name == "describe_step" || name == "lookup_blocks")
            fail("Use --draft with a project query or edit.");
        arguments["proposal_id"] = prepareDraft(session, options.value("--draft"));
        if (editing && arguments.contains("steps") && !arguments.contains("keep_steps"))
            arguments["keep_steps"] = session.draft->plan.value("steps").toArray().size();
    }
    const bool save = options.contains("--approve");
    if (save != options.contains("--output") || (save && (!editing || options.contains("--png"))))
        fail("To save, repeat a preview with --approve REVIEW_TOKEN and --output new.strata. Omit --png.");
    if (save && editing) {
        // Views never change the proposed geometry. Reusing the exact preview
        // arguments on approval should not require an additional image path.
        schema::validate(arguments, toolInfo(name)["inputSchema"].toObject());
        arguments.remove("views");
        arguments.remove("compare");
    }
    QString png;
    if (name == "render_view" && arguments.contains("pixels")) {
        if (options.contains("--png"))
            fail("Omit --png to get block information at pixels.");
    } else if (options.contains("--png")) {
        if (!editing && name != "render_view")
            fail("Use --png with a preview or render_view.");
        png = newOutput(options.value("--png"), "png");
        if (editing && !arguments.contains("views") && !arguments.value("compare").toBool())
            arguments["views"] = Array{2};
    } else if (name == "render_view" || arguments.contains("views") || arguments.value("compare").toBool())
        fail("Choose a new PNG path with --png new.png.");
    auto result = live ? callLive(openSession(), name, arguments) : session.call(name, arguments);
    if (save && (!session.draft || result.value("inspection").toBool()))
        fail("An inspection has no edits to save.");
    if (editing && !live && session.draft && !result.value("inspection").toBool()) {
        auto token = reviewToken(digest, *session.draft);
        if (save) {
            if (options.value("--approve") != token)
                fail("Review token mismatch. Preview this input and plan again before saving.");
            session.output = newOutput(options.value("--output"), "strata");
            auto saved =
                session.call("apply_proposal", {{"proposal_id", session.proposalId}, {"approve", true}});
            saved.remove("proposal_id");
            return saved;
        }
        result.remove("proposal_id");
        result.remove("output_enabled");
        result["review_token"] = token;
    }
    if (!png.isEmpty()) {
        auto image = QByteArray::fromBase64(result.take("png_base64").toString().toLatin1());
        if (image.isEmpty())
            fail("Missing preview image.");
        writeNew(png, image);
        result["png"] = png;
    }
    if (!live)
        removeSessionFields(result);
    return result;
}
} // namespace

// PowerShell decodes program output with a legacy code page. Escaped characters
// are the same JSON and survive it.
static QByteArray printable(const Object &value) {
    auto bytes = compact(value);
#ifdef Q_OS_WIN
    QByteArray ascii;
    ascii.reserve(bytes.size());
    for (auto c : QString::fromUtf8(bytes))
        if (c.unicode() < 128)
            ascii += char(c.unicode());
        else
            ascii += "\\u" + QByteArray::number(c.unicode(), 16).rightJustified(4, '0');
    return ascii;
#else
    return bytes;
#endif
}

int runAssistAgent(const QStringList &args) {
    try {
        auto result = run(args.mid(args.value(1) == "--help" ? 1 : 2));
        std::cout << printable(result).constData() << std::endl;
        return 0;
    } catch (const std::exception &ex) {
        std::cerr << printable({{"error", QString::fromUtf8(ex.what())}}).constData() << std::endl;
        return 1;
    }
}
