#pragma once

#include <cstddef>
#include <vector>

// Where the pages of a PDF break (pdfrender.cpp): plain geometry, so a test can check it.

// A line of text or an image of a part, in document px: a break never cuts one that fits a page.
struct PlanBox {
    double top;
    double bottom;
};

// One laid-out document: its height in document px, the scale to page px, whether it stays on a
// page with the next part's start (a message's header), and its lines and images.
struct PlanPart {
    double height;
    double scale;
    bool keepWithNext;
    std::vector<PlanBox> boxes;
};

// A slice of a part from `top` to `end` (document px), drawn at `y` (page px), on a new page when
// `newPage`.
struct PlanSlice {
    size_t part;
    double top;
    double end;
    double y;
    bool newPage;
};

std::vector<PlanSlice> planPages(const std::vector<PlanPart>& parts, double pageHeight);
