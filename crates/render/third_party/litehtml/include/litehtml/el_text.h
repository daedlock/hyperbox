#ifndef LH_EL_TEXT_H
#define LH_EL_TEXT_H

#include "element.h"
#include "document.h"

namespace litehtml
{
	class el_text : public element
	{
	protected:
		string			m_text;
		string			m_transformed_text;
		size			m_size;
		bool			m_use_transformed;
		bool			m_draw_spaces;
	public:
		el_text(const char* text, const document::ptr& doc);

		void				get_text(string& text) const override;
		void				compute_styles(bool recursive) override;
		bool				is_text() const override { return true; }

		void draw(uint_ptr hdc, pixel_t x, pixel_t y, const position *clip, const std::shared_ptr<render_item> &ri) override;
		string				dump_get_name() override;
		std::vector<std::tuple<string, string>> dump_get_attrs() override;
		std::shared_ptr<render_item> create_render_item(const std::shared_ptr<render_item>& parent_ri) override;

		// Hyperbox: the parts of a word that breaks inside (render_item_text). The text the element
		// shows (transformed when text-transform asks), a part of it as bytes, the width of a part,
		// and how many bytes of a part fit a width: the longest run of whole letters (a letter keeps
		// its combining marks) no wider than `width`, at least one letter when `at_least_one`, else
		// 0 when none fits. `min_letter_width` is the widest single letter: the least width of the
		// word when it may break anywhere.
		const string&		shown_text() const { return m_use_transformed ? m_transformed_text : m_text; }
		string				part(int from, int count) const;
		pixel_t				part_width(int from, int count);
		int					fit_bytes(pixel_t width, int from, int count, bool at_least_one);
		pixel_t				min_letter_width();
	protected:
		void				get_content_size(size& sz, pixel_t max_width) override;
	};
}

#endif  // LH_EL_TEXT_H
