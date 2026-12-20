#include "pdfplan.h"

#include <algorithm>

namespace {

// A part starts on a new page when less than this share of the page is left and it does not fit
// whole.
constexpr double kMinRoom = 1.0 / 6.0;
// The space between two parts, in page px.
constexpr double kGap = 16.0;

// Where the slice that starts at `top` ends: `top + room`, moved up to the top of the first box
// it would cut. One taller than a page is cut.
double sliceEnd(const std::vector<PlanBox>& boxes, double top, double room)
{
    double end = top + room;
    for (bool moved = true; moved;) {
        moved = false;
        for (const PlanBox& box : boxes) {
            if (box.top > top && box.top < end && box.bottom > end) {
                end = box.top;
                moved = true;
            }
        }
    }
    return end;
}

} // namespace

std::vector<PlanSlice> planPages(const std::vector<PlanPart>& parts, double pageHeight)
{
    std::vector<PlanSlice> slices;
    const auto start = [pageHeight](const PlanPart& one) {
        return std::min(one.height * one.scale, pageHeight * kMinRoom);
    };
    double cursor = 0;
    for (size_t i = 0; i < parts.size(); ++i) {
        const PlanPart& part = parts[i];
        // A part kept with the next one needs room for the next one's start.
        double room = start(part);
        if (part.keepWithNext && i + 1 < parts.size()) {
            room = std::min(part.height * part.scale + start(parts[i + 1]), pageHeight);
        }
        bool newPage = cursor > 0 && pageHeight - cursor < room;
        if (newPage) cursor = 0;
        double top = 0;
        while (top < part.height) {
            const double left = (pageHeight - cursor) / part.scale;
            const double end = top + left >= part.height ? part.height : sliceEnd(part.boxes, top, left);
            slices.push_back({ i, top, end, cursor, newPage });
            cursor += (end - top) * part.scale;
            top = end;
            newPage = top < part.height;
            if (newPage) cursor = 0;
        }
        cursor += kGap;
    }
    return slices;
}

// The plan of `count` parts, for tests (src/pdf/tests.rs): writes at most `capacity` slices to
// `out` and returns how many there are.
extern "C" {
struct HbPlanPart {
    double height;
    double scale;
    bool keepWithNext;
    const PlanBox* boxes;
    size_t boxCount;
};

size_t hyperbox_render_pdf_plan(const HbPlanPart* parts, size_t count, double pageHeight, PlanSlice* out,
                                size_t capacity)
{
    std::vector<PlanPart> plan;
    plan.reserve(count);
    for (size_t i = 0; i < count; ++i) {
        const HbPlanPart& part = parts[i];
        plan.push_back({ part.height, part.scale, part.keepWithNext,
                         std::vector<PlanBox>(part.boxes, part.boxes + part.boxCount) });
    }
    const std::vector<PlanSlice> slices = planPages(plan, pageHeight);
    std::copy_n(slices.begin(), std::min(capacity, slices.size()), out);
    return slices.size();
}
}
