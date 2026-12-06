#include "render_inline_context.h"
#include "document.h"
#include "iterators.h"
#include "types.h"
#include "el_text.h"
#include "render_inline.h"
#include <algorithm>

namespace
{
	// Hyperbox: the words broken by the last layout join again before a new one: its width may
	// differ. A continuation item goes, and the first part holds the whole word again.
	void join_broken_words(const std::shared_ptr<litehtml::render_item>& ri)
	{
		auto& kids = ri->children();
		for (auto it = kids.begin(); it != kids.end();)
		{
			if (auto text = std::dynamic_pointer_cast<litehtml::render_item_text>(*it))
			{
				if (text->is_continuation())
				{
					it = kids.erase(it);
					continue;
				}
				text->reset_part();
			} else if ((*it)->src_el()->css().get_display() == litehtml::display_inline && (*it)->src_el()->css().get_float() == litehtml::float_none)
			{
				join_broken_words(*it);
			}
			++it;
		}
	}

	// Whether the text may break inside a word, and whether anywhere (word-break: break-all,
	// overflow-wrap: anywhere) or only where no other break is possible (overflow-wrap:
	// break-word). A line that does not wrap (nowrap, pre) breaks nowhere.
	enum class word_breaks { none, when_needed, anywhere };

	word_breaks breaks_of(const litehtml::css_properties& css)
	{
		const litehtml::white_space ws = css.get_white_space();
		if (ws == litehtml::white_space_nowrap || ws == litehtml::white_space_pre) return word_breaks::none;
		if (css.get_word_break() == litehtml::word_break_break_all || css.get_overflow_wrap() == litehtml::overflow_wrap_anywhere)
			return word_breaks::anywhere;
		if (css.get_overflow_wrap() == litehtml::overflow_wrap_break_word) return word_breaks::when_needed;
		return word_breaks::none;
	}

	// The breaks a text item allows: none for a space, a <br> or an inline box.
	word_breaks word_break_of(const std::unique_ptr<litehtml::line_box_item>& item)
	{
		if (item->get_type() != litehtml::line_box_item::type_text_part) return word_breaks::none;
		const auto& el = item->get_el()->src_el();
		if (el->css().get_display() != litehtml::display_inline_text || el->is_white_space() || el->is_break()) return word_breaks::none;
		if (!std::dynamic_pointer_cast<litehtml::render_item_text>(item->get_el())) return word_breaks::none;
		return breaks_of(el->css());
	}

	// Breaks the item's word so that its first part fits `width`: the item keeps that part, and
	// a continuation item of the same element follows it among its siblings, so the layout
	// places it next. Nothing happens when the whole word fits or when no letter does.
	void break_word(const std::unique_ptr<litehtml::line_box_item>& item, litehtml::pixel_t width, bool at_least_one, word_breaks breaks)
	{
		const auto ri = std::static_pointer_cast<litehtml::render_item_text>(item->get_el());
		auto* text = static_cast<litehtml::el_text*>(ri->src_el().get());
		const int from = ri->part_from();
		const int count = ri->part_count();
		const int whole = count < 0 ? (int) text->shown_text().size() - from : count;
		const int bytes = text->fit_bytes(width, from, count, at_least_one);
		if (bytes <= 0 || bytes >= whole) return;
		const auto parent = ri->parent();
		if (!parent) return;
		auto rest = std::make_shared<litehtml::render_item_text>(ri->src_el());
		rest->parent(parent);
		rest->set_part(from + bytes, whole - bytes, true);
		ri->set_part(from, bytes, ri->is_continuation());
		auto& siblings = parent->children();
		const auto at = std::find(siblings.begin(), siblings.end(), ri);
		siblings.insert(at == siblings.end() ? at : std::next(at), rest);
		ri->pos().width = text->part_width(from, bytes);
		// A break made only because no other was possible does not count for the least width
		// (CSS Text 3, 5.5): a table cell with such a word still widens to the whole word, as in
		// browsers. A word that may break anywhere is as narrow as its parts.
		item->set_rendered_min_width(breaks == word_breaks::anywhere ? ri->pos().width : text->part_width(from, whole));
	}
}

litehtml::pixel_t litehtml::render_item_inline_context::_render_content(pixel_t /*x*/, pixel_t /*y*/, bool /*second_pass*/, const containing_block_context &self_size, formatting_context* fmt_ctx)
{
    m_line_boxes.clear();
	m_max_line_width = 0;
	join_broken_words(shared_from_this());

    white_space ws = src_el()->css().get_white_space();
    bool skip_spaces = false;
    if (ws == white_space_normal ||
        ws == white_space_nowrap ||
        ws == white_space_pre_line)
    {
        skip_spaces = true;
    }

    bool was_space = false;

    go_inside_inline go_inside_inlines_selector;
    inline_selector select_inlines;
    elements_iterator inlines_iter(true, &go_inside_inlines_selector, &select_inlines);

    inlines_iter.process(shared_from_this(), [&](const std::shared_ptr<render_item>& el, iterator_item_type item_type)
        {
			switch (item_type)
			{
				case iterator_item_type_child:
					{
						// skip spaces to make rendering a bit faster
						if (skip_spaces)
						{
							if (el->src_el()->is_white_space())
							{
								if (was_space)
								{
									el->skip(true);
									return;
								} else
								{
									was_space = true;
								}
							} else
							{
								// skip all spaces after line break
								was_space = el->src_el()->is_break();
							}
						}
						// place element into rendering flow
						place_inline(std::make_unique<line_box_item>(el), self_size, fmt_ctx);
					}
					break;

				case iterator_item_type_start_parent:
					{
						el->clear_inline_boxes();
						place_inline(std::make_unique<lbi_start>(el), self_size, fmt_ctx);
					}
					break;

				case iterator_item_type_end_parent:
				{
					place_inline(std::make_unique<lbi_end>(el), self_size, fmt_ctx);
				}
					break;
			}
        });

    finish_last_box(true, self_size);

    if (!m_line_boxes.empty())
    {
        if (collapse_top_margin())
        {
            pixel_t old_top = m_margins.top;
            m_margins.top = std::max(m_line_boxes.front()->top_margin(), m_margins.top);
            if (m_margins.top != old_top)
            {
                fmt_ctx->update_floats(m_margins.top - old_top, shared_from_this());
            }
        }
        if (collapse_bottom_margin())
        {
            m_margins.bottom = std::max(m_line_boxes.back()->bottom_margin(), m_margins.bottom);
            m_pos.height = m_line_boxes.back()->bottom() - m_line_boxes.back()->bottom_margin();
        }
        else
        {
            m_pos.height = m_line_boxes.back()->bottom();
        }
    }

    return m_max_line_width;
}

void litehtml::render_item_inline_context::fix_line_width(element_float flt,
														  const containing_block_context &self_size,
														  formatting_context* fmt_ctx)
{
    if(!m_line_boxes.empty())
    {
		auto el_front = m_line_boxes.back()->get_first_text_part();

        std::vector<std::shared_ptr<render_item>> els;
        bool was_cleared = false;
        if(el_front && el_front->src_el()->css().get_clear() != clear_none)
        {
            if(el_front->src_el()->css().get_clear() == clear_both)
            {
                was_cleared = true;
            } else
            {
                if(	(flt == float_left	&& el_front->src_el()->css().get_clear() == clear_left) ||
                       (flt == float_right	&& el_front->src_el()->css().get_clear() == clear_right) )
                {
                    was_cleared = true;
                }
            }
        }

        if(!was_cleared)
        {
			std::list<std::unique_ptr<line_box_item> > items = std::move(m_line_boxes.back()->items());
            m_line_boxes.pop_back();

            for(auto& item : items)
            {
                place_inline(std::move(item), self_size, fmt_ctx);
            }
        } else
        {
            pixel_t line_top = 0;
            line_top = m_line_boxes.back()->top();

            pixel_t line_left	= 0;
            pixel_t line_right	= self_size.render_width;
            fmt_ctx->get_line_left_right(line_top, self_size.render_width, line_left, line_right);

            if(m_line_boxes.size() == 1)
            {
                // Hyperbox: the marker room and the indent come off the start side (the right of a right-to-left block).
                pixel_t& start = src_el()->css().get_direction() == direction_rtl ? line_right : line_left;
                const pixel_t sign = src_el()->css().get_direction() == direction_rtl ? -1 : 1;
                if (src_el()->css().get_list_style_type() != list_style_type_none && src_el()->css().get_list_style_position() == list_style_position_inside)
                {
                    pixel_t sz_font = src_el()->css().get_font_size();
                    start += sign * sz_font;
                }

                if (src_el()->css().get_text_indent().val() != 0)
                {
                    start += sign * src_el()->css().get_text_indent().calc_percent(self_size.width);
                }

            }

            auto items = m_line_boxes.back()->new_width(line_left, line_right);
            for(auto& item : items)
            {
                place_inline(std::move(item), self_size, fmt_ctx);
            }
        }
    }
}

std::list<std::unique_ptr<litehtml::line_box_item> > litehtml::render_item_inline_context::finish_last_box(bool end_of_render, const containing_block_context &self_size)
{
	std::list<std::unique_ptr<line_box_item> > ret;

    if(!m_line_boxes.empty())
    {
		ret = m_line_boxes.back()->finish(end_of_render, self_size);

        if(m_line_boxes.back()->is_empty() && end_of_render)
        {
			// remove the last empty line
            m_line_boxes.pop_back();
        } else
		{
			m_max_line_width = std::max(m_max_line_width, m_line_boxes.back()->min_width());
		}
    }
    return ret;
}

litehtml::pixel_t litehtml::render_item_inline_context::new_box(const std::unique_ptr<line_box_item>& el, line_context& line_ctx, const containing_block_context &self_size, formatting_context* fmt_ctx)
{
	auto items = finish_last_box(false, self_size);
	pixel_t line_top = 0;
	if(!m_line_boxes.empty())
	{
		line_top = m_line_boxes.back()->bottom();
	}
    line_ctx.top = fmt_ctx->get_cleared_top(el->get_el(), line_top);

    line_ctx.left = 0;
    line_ctx.right = self_size.render_width;
    line_ctx.fix_top();
	fmt_ctx->get_line_left_right(line_ctx.top, self_size.render_width, line_ctx.left, line_ctx.right);

    if(el->get_el()->src_el()->is_inline() || el->get_el()->src_el()->is_block_formatting_context())
    {
        if (el->get_el()->width() > line_ctx.right - line_ctx.left)
        {
            line_ctx.top = fmt_ctx->find_next_line_top(line_ctx.top, el->get_el()->width(), self_size.render_width);
            line_ctx.left = 0;
            line_ctx.right = self_size.render_width;
            line_ctx.fix_top();
			fmt_ctx->get_line_left_right(line_ctx.top, self_size.render_width, line_ctx.left, line_ctx.right);
        }
    }

    pixel_t first_line_margin = 0;
    pixel_t text_indent = 0;
    if(m_line_boxes.empty())
    {
        if(src_el()->css().get_list_style_type() != list_style_type_none && src_el()->css().get_list_style_position() == list_style_position_inside)
        {
            pixel_t sz_font = src_el()->css().get_font_size();
            first_line_margin = sz_font;
        }
        if(src_el()->css().get_text_indent().val() != 0)
        {
            text_indent = src_el()->css().get_text_indent().calc_percent(self_size.width);
        }
    }

	// Hyperbox: a right-to-left line is laid out mirrored within its box, so the first line's
	// marker room and indent come off its right end.
	const bool rtl = css().get_direction() == direction_rtl;
    m_line_boxes.emplace_back(std::make_unique<line_box>(
			line_ctx.top,
			line_ctx.left + (rtl ? 0 : first_line_margin + text_indent), line_ctx.right - (rtl ? first_line_margin + text_indent : 0),
			css().line_height(),
			css().get_font_metrics(),
			css().resolved_text_align(),
			css().get_direction() == direction_rtl));

	// Add items returned by finish_last_box function into the new line
	for(auto& it : items)
	{
		m_line_boxes.back()->add_item(std::move(it));
	}

    return line_ctx.top;
}

void litehtml::render_item_inline_context::place_inline(std::unique_ptr<line_box_item> item, const containing_block_context &self_size, formatting_context* fmt_ctx)
{
    if(item->get_el()->src_el()->css().get_display() == display_none) return;

    if(item->get_el()->src_el()->is_float())
    {
        pixel_t line_top = 0;
        if(!m_line_boxes.empty())
        {
            line_top = m_line_boxes.back()->top();
        }
        pixel_t ret = place_float(item->get_el(), line_top, self_size, fmt_ctx);
		if(ret > m_max_line_width)
		{
			m_max_line_width = ret;
		}
		return;
    }

    line_context line_ctx;
    if (!m_line_boxes.empty())
    {
        line_ctx.top = m_line_boxes.back().get()->top();
    }
    line_ctx.right = self_size.render_width;
    line_ctx.fix_top();
	fmt_ctx->get_line_left_right(line_ctx.top, self_size.render_width, line_ctx.left, line_ctx.right);

	if(item->get_type() == line_box_item::type_text_part)
	{
		if(item->get_el()->src_el()->is_inline_box())
		{
			pixel_t min_rendered_width = item->get_el()->render(line_ctx.left, line_ctx.top, self_size.new_width(line_ctx.right), fmt_ctx);
			if(min_rendered_width < item->get_el()->width() && item->get_el()->src_el()->css().get_width().is_predefined())
			{
				item->get_el()->render(line_ctx.left, line_ctx.top, self_size.new_width(min_rendered_width), fmt_ctx);
			}
			item->set_rendered_min_width(min_rendered_width);
		} else if(item->get_el()->src_el()->css().get_display() == display_inline_text)
		{
			litehtml::size sz;
			item->get_el()->src_el()->get_content_size(sz, line_ctx.right);
			// Hyperbox: an item that holds one part of a broken word is as wide as that part.
			const auto part = std::dynamic_pointer_cast<render_item_text>(item->get_el());
			if (part && part->is_part())
			{
				sz.width = static_cast<el_text*>(part->src_el().get())->part_width(part->part_from(), part->part_count());
			}
			item->get_el()->pos() = sz;
			item->set_rendered_min_width(sz.width);
		}
	}

	// Hyperbox: a word that may break anywhere (word-break: break-all, overflow-wrap: anywhere)
	// fills the rest of its line first: the part that fits stays, the rest goes on as an item
	// of its own (CSS Text 3, 5.2).
	if (!m_line_boxes.empty() && word_break_of(item) == word_breaks::anywhere)
	{
		const pixel_t free = m_line_boxes.back()->free_width();
		if (item->width() > free && free > 0 && m_line_boxes.back()->get_first_text_part())
		{
			break_word(item, free, false, word_breaks::anywhere);
		}
	}

    bool add_box = true;
    if(!m_line_boxes.empty())
    {
        if(m_line_boxes.back()->can_hold(item, src_el()->css().get_white_space()))
        {
            add_box = false;
        }
    }
    if(add_box)
    {
        new_box(item, line_ctx, self_size, fmt_ctx);
    } else if(!m_line_boxes.empty())
    {
        line_ctx.top = m_line_boxes.back()->top();
    }

	// Hyperbox: a word wider than its whole line breaks where its last letter fits (CSS Text 3,
	// 5.5), when no other break is possible on the line: it is the line's first text. At least
	// one letter goes on each line. A line with no width at all is a measure of the least width
	// (a table cell's): there, overflow-wrap: break-word keeps the word whole (its breaks do not
	// count for the least width), and a word that may break anywhere is as narrow as one letter.
	if (!m_line_boxes.empty() && !m_line_boxes.back()->get_first_text_part())
	{
		const word_breaks breaks = word_break_of(item);
		const pixel_t free = m_line_boxes.back()->free_width();
		if (breaks != word_breaks::none && item->width() > free && (free > 0 || breaks == word_breaks::anywhere))
		{
			break_word(item, std::max<pixel_t>(free, 0), true, breaks);
		}
	}

    if (line_ctx.top != line_ctx.calculatedTop)
    {
        line_ctx.left = 0;
        line_ctx.right = self_size.render_width;
        line_ctx.fix_top();
		fmt_ctx->get_line_left_right(line_ctx.top, self_size.render_width, line_ctx.left, line_ctx.right);
    }

    if(!item->get_el()->src_el()->is_inline())
    {
        if(m_line_boxes.size() == 1)
        {
            if(collapse_top_margin())
            {
                pixel_t shift = item->get_el()->margin_top();
                if(shift >= 0)
                {
                    line_ctx.top -= shift;
                    m_line_boxes.back()->y_shift(-shift);
                }
            }
        } else
        {
            pixel_t shift = 0;
            pixel_t prev_margin = m_line_boxes[m_line_boxes.size() - 2]->bottom_margin();

            if(prev_margin > item->get_el()->margin_top())
            {
                shift = item->get_el()->margin_top();
            } else
            {
                shift = prev_margin;
            }
            if(shift >= 0)
            {
                line_ctx.top -= shift;
                m_line_boxes.back()->y_shift(-shift);
            }
        }
    }

	m_line_boxes.back()->add_item(std::move(item));
}

void litehtml::render_item_inline_context::apply_vertical_align(pixel_t own_height)
{
    if(!m_line_boxes.empty())
    {
        pixel_t add = 0;
        pixel_t content_height	= std::max(m_line_boxes.back()->bottom(), own_height);

        if(m_pos.height > content_height)
        {
            switch(src_el()->css().get_vertical_align())
            {
                case va_middle:
                    add = (m_pos.height - content_height) / 2;
                    break;
                case va_bottom:
                    add = m_pos.height - content_height;
                    break;
                default:
                    add = 0;
                    break;
            }
        }

        if(add != 0)
        {
            for(auto & box : m_line_boxes)
            {
                box->y_shift(add);
            }
        }
    }
}

litehtml::pixel_t litehtml::render_item_inline_context::get_first_baseline()
{
	pixel_t bl;
	if(!m_line_boxes.empty())
	{
		const auto &line = m_line_boxes.front();
		bl = line->bottom() - line->baseline() + content_offset_top();
	} else
	{
		bl = height() - margin_bottom();
	}
	return bl;
}

litehtml::pixel_t litehtml::render_item_inline_context::get_last_baseline()
{
	pixel_t bl;
	if(!m_line_boxes.empty())
	{
		const auto &line = m_line_boxes.back();
		bl = line->bottom() - line->baseline() + content_offset_top();
	} else
	{
		bl = height();
	}
	return bl;
}
