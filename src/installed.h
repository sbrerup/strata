#pragma once
#include "reconcile.h"

// Separate installed changes from the ordinary per-cell additions and site context.
Set compareInstallations(const World &design, const Tag &installed, SiteReview &review);
QString describeDetail(const Tag &data);
QString changedDetails(const Tag &before, const Tag &after);
