#pragma once
#include "world.h"
struct Assets;
struct Editor;
void showStyle(Editor &editor);

Pattern roofOption(Pos size, Id stairs, Id trim, bool hip);
QPixmap stylePreview(Assets &assets, const Pattern &pattern);
