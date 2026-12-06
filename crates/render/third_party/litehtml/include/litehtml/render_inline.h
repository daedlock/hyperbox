#ifndef LITEHTML_RENDER_INLINE_H
#define LITEHTML_RENDER_INLINE_H

#include "render_item.h"
#include "types.h"

namespace litehtml
{
	class render_item_inline : public render_item
	{
	protected:
		position::vector m_boxes;

	public:
		explicit render_item_inline(std::shared_ptr<element>  src_el) : render_item(std::move(src_el))
		{}

		void get_inline_boxes( position::vector& boxes ) const override { boxes = m_boxes; }
		void set_inline_boxes( position::vector& boxes ) override { m_boxes = boxes; }
		void add_inline_box( const position& box ) override { m_boxes.emplace_back(box); };
		void clear_inline_boxes() override { m_boxes.clear(); }
		pixel_t get_first_baseline() override
		{
			return src_el()->css().get_font_metrics().height - src_el()->css().get_font_metrics().base_line();
		}
		pixel_t get_last_baseline() override
		{
			return src_el()->css().get_font_metrics().height - src_el()->css().get_font_metrics().base_line();
		}

		std::shared_ptr<render_item> clone() override
		{
			return std::make_shared<render_item_inline>(src_el());
		}
		virtual void y_shift(pixel_t shift) override
		{
			if(css().get_display() == display_inline_text)
			{
				render_item::y_shift(shift);
			}
			for(auto& box : m_boxes)
			{
				box.y += shift;
			}
		}
	};

	// Hyperbox: the render item of a text (a word or a space). A word wider than its line breaks
	// where its last letter fits (overflow-wrap, word-break; CSS Text 3, 5.5): this item then
	// holds the first part of the word, and a continuation item of the same element, inserted
	// after it, holds the rest. The parts are byte ranges of the text the element shows; a
	// layout joins them again before it starts, since its width may differ.
	class render_item_text : public render_item_inline
	{
		int m_from = 0;
		int m_count = -1;
		bool m_continuation = false;
	public:
		explicit render_item_text(std::shared_ptr<element> src_el) : render_item_inline(std::move(src_el)) {}

		bool is_part() const { return m_from > 0 || m_count >= 0; }
		bool is_continuation() const { return m_continuation; }
		int part_from() const { return m_from; }
		int part_count() const { return m_count; }
		void set_part(int from, int count, bool continuation)
		{
			m_from = from;
			m_count = count;
			m_continuation = continuation;
		}
		void reset_part() { set_part(0, -1, false); }

		std::shared_ptr<render_item> clone() override
		{
			return std::make_shared<render_item_text>(src_el());
		}
	};
}

#endif //LITEHTML_RENDER_INLINE_H

