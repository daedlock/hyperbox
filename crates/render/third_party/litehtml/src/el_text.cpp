#include "html.h"
#include "el_text.h"
#include "render_item.h"
#include "document_container.h"
#include "render_inline.h"
#include "utf8_strings.h"

litehtml::el_text::el_text(const char* text, const document::ptr& doc) : element(doc)
{
	if(text)
	{
		m_text = text;
	}
	m_use_transformed	= false;
	m_draw_spaces		= true;
	css_w().set_display(display_inline_text);
}

void litehtml::el_text::get_content_size( size& sz, pixel_t /*max_width*/ )
{
	sz = m_size;
}

void litehtml::el_text::get_text( string& text ) const
{
	text += m_text;
}

void litehtml::el_text::compute_styles(bool /*recursive*/)
{
	element::ptr el_parent = parent();
	if (el_parent)
	{
		css_w().line_height_w() = el_parent->css().line_height();
		css_w().set_font(el_parent->css().get_font());
		css_w().set_font_metrics(el_parent->css().get_font_metrics());
		css_w().set_white_space(el_parent->css().get_white_space());
		// Hyperbox: where a word wider than its line may break.
		css_w().set_overflow_wrap(el_parent->css().get_overflow_wrap());
		css_w().set_word_break(el_parent->css().get_word_break());
		css_w().set_text_transform(el_parent->css().get_text_transform());
		// Hyperbox: the text reads in its block's direction (the host shapes and orders it so).
		css_w().set_direction(el_parent->css().get_direction());
	}
	css_w().set_display(display_inline_text);
	css_w().set_float(float_none);

	if(m_css.get_text_transform() != text_transform_none)
	{
		m_transformed_text	= m_text;
		m_use_transformed = true;
		get_document()->container()->transform_text(m_transformed_text, m_css.get_text_transform());
	} else
	{
		m_use_transformed = false;
	}

	element::ptr p = parent();
	while(p && p->css().get_display() == display_inline)
	{
		if(p->css().get_position() == element_position_relative)
		{
			css_w().set_offsets(p->css().get_offsets());
			css_w().set_position(element_position_relative);
			break;
		}
		p = p->parent();
	}
	if(p)
	{
		css_w().set_position(element_position_static);
	}

	if(is_white_space())
	{
		m_transformed_text = " ";
		m_use_transformed = true;
	} else
	{
		if(m_text == "\t")
		{
			m_transformed_text = "    ";
			m_use_transformed = true;
		}
		if(m_text == "\n" || m_text == "\r")
		{
			m_transformed_text = "";
			m_use_transformed = true;
		}
	}

	font_metrics fm;
	uint_ptr font = 0;
	if (el_parent)
	{
		font = el_parent->css().get_font();
		fm = el_parent->css().get_font_metrics();
	}
	if(is_break() || !font)
	{
		m_size.height	= 0;
		m_size.width	= 0;
	} else
	{
		m_size.height	= fm.height;
		m_size.width	= get_document()->container()->text_width(m_use_transformed ? m_transformed_text.c_str() : m_text.c_str(), font);
	}
	m_draw_spaces = fm.draw_spaces;
}

void litehtml::el_text::draw(uint_ptr hdc, pixel_t x, pixel_t y, const position *clip, const std::shared_ptr<render_item> &ri)
{
	if(is_white_space() && !m_draw_spaces)
	{
		return;
	}

	position pos = ri->pos();
	pos.x	+= x;
	pos.y	+= y;
	pos.round();

	if(pos.does_intersect(clip))
	{
		element::ptr el_parent = parent();
		if (el_parent)
		{
			document::ptr doc = get_document();

			uint_ptr font = el_parent->css().get_font();
			if(font)
			{
				web_color color = el_parent->css().get_color();
				// Hyperbox: an item that holds one part of a broken word draws that part.
				const auto part_ri = std::dynamic_pointer_cast<render_item_text>(ri);
				if (part_ri && part_ri->is_part())
				{
					const string text = part(part_ri->part_from(), part_ri->part_count());
					doc->container()->draw_text(hdc, text.c_str(), font, color, pos, css().get_direction() == direction_rtl);
				} else
				{
					doc->container()->draw_text(hdc, m_use_transformed ? m_transformed_text.c_str() : m_text.c_str(), font,
												color, pos, css().get_direction() == direction_rtl);
				}
			}
		}
	}
}

litehtml::string litehtml::el_text::dump_get_name()
{
	return "text: \"" + get_escaped_string(m_text) + "\"";
}

std::vector<std::tuple<litehtml::string, litehtml::string>> litehtml::el_text::dump_get_attrs()
{
	return {};
}

std::shared_ptr<litehtml::render_item> litehtml::el_text::create_render_item(const std::shared_ptr<render_item>& parent_ri)
{
	// Hyperbox: a text's item can hold one part of its word (render_item_text).
	auto ret = std::make_shared<render_item_text>(shared_from_this());
	ret->parent(parent_ri);
	return ret;
}

litehtml::string litehtml::el_text::part(int from, int count) const
{
	const string& text = shown_text();
	if (from < 0 || from >= (int) text.size()) return "";
	return count < 0 ? text.substr(from) : text.substr(from, count);
}

litehtml::pixel_t litehtml::el_text::part_width(int from, int count)
{
	element::ptr el_parent = parent();
	if (!el_parent) return 0;
	const uint_ptr font = el_parent->css().get_font();
	if (!font) return 0;
	return get_document()->container()->text_width(part(from, count).c_str(), font);
}

namespace
{
	// A combining mark, a joiner or a variation selector stays with the letter before it.
	bool is_mark(char32_t c)
	{
		return (c >= 0x0300 && c <= 0x036F) || (c >= 0x0483 && c <= 0x0489) || (c >= 0x0591 && c <= 0x05BD) || c == 0x05BF
			|| c == 0x05C1 || c == 0x05C2 || c == 0x05C4 || c == 0x05C5 || c == 0x05C7 || (c >= 0x0610 && c <= 0x061A)
			|| (c >= 0x064B && c <= 0x065F) || c == 0x0670 || (c >= 0x06D6 && c <= 0x06DC) || (c >= 0x06DF && c <= 0x06E4)
			|| c == 0x06E7 || c == 0x06E8 || (c >= 0x06EA && c <= 0x06ED) || (c >= 0x0900 && c <= 0x0903)
			|| (c >= 0x093A && c <= 0x094F) || (c >= 0x0951 && c <= 0x0957) || (c >= 0x0962 && c <= 0x0963)
			|| c == 0x0E31 || (c >= 0x0E34 && c <= 0x0E3A) || (c >= 0x0E47 && c <= 0x0E4E) || c == 0x200C || c == 0x200D
			|| (c >= 0x20D0 && c <= 0x20FF) || (c >= 0xFE00 && c <= 0xFE0F) || (c >= 0x1F3FB && c <= 0x1F3FF)
			|| (c >= 0xE0100 && c <= 0xE01EF);
	}

	int utf8_length(char32_t c)
	{
		return c < 0x80 ? 1 : c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
	}

	// The byte offsets, from 0, where a letter (with its marks) ends inside `text`.
	std::vector<int> letter_ends(const litehtml::string& text)
	{
		std::vector<int> ends;
		const std::u32string letters = (const char32_t*) litehtml::utf8_to_utf32(text);
		int at = 0;
		for (size_t i = 0; i < letters.size(); i++)
		{
			at += utf8_length(letters[i]);
			if (i + 1 < letters.size() && is_mark(letters[i + 1])) continue;
			ends.push_back(at);
		}
		return ends;
	}
}

int litehtml::el_text::fit_bytes(pixel_t width, int from, int count, bool at_least_one)
{
	const string text = part(from, count);
	const std::vector<int> ends = letter_ends(text);
	if (ends.empty()) return 0;
	// The longest prefix no wider than `width`: its width grows with its length.
	int low = 0, high = (int) ends.size();
	while (low < high)
	{
		const int mid = (low + high + 1) / 2;
		if (part_width(from, ends[mid - 1]) <= width) low = mid; else high = mid - 1;
	}
	if (low == 0 && at_least_one) low = 1;
	return low == 0 ? 0 : ends[low - 1];
}

litehtml::pixel_t litehtml::el_text::min_letter_width()
{
	pixel_t widest = 0;
	int from = 0;
	for (int end : letter_ends(shown_text()))
	{
		widest = std::max(widest, part_width(from, end - from));
		from = end;
	}
	return widest;
}
