#pragma once
#include <QtCore>

namespace assist::schema {
using Object = QJsonObject;
using Array = QJsonArray;
// One vocabulary for editor plans, MCP discovery, CLI help and execution.
Object integer(int lo, int hi);
Object string(int max = 160);
Object list(Object items, int min, int max);
Object choice(Array options);
Object object(Object properties, Array required = {});
Object coordinate();
Object region();
Object steps();
Object operation(const QString &name);
QStringList operations();
bool canIncludeCopies(const Object &step);
void validate(const Object &args, const Object &schema, const QString &path = {});
void validateStep(const Object &step);
} // namespace assist::schema
