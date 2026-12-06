#include "el_image.h"
#include "render_image.h"
#include "document_container.h"
#include "el_text.h"
#include "el_space.h"

litehtml::el_image::el_image(const document::ptr& doc) : html_tag(doc)
{
	m_css.set_display(display_inline_block);
}

void litehtml::el_image::get_content_size( size& sz, pixel_t /*max_width*/ )
{
	get_document()->container()->get_image_size(m_src.c_str(), nullptr, sz);
}

bool litehtml::el_image::is_replaced() const
{
	return !m_alt_shown;
}

void litehtml::el_image::parse_attributes()
{
	m_src = get_attr("src", "");

	// https://html.spec.whatwg.org/multipage/rendering.html#attributes-for-embedded-content-and-images:the-img-element-5
	const char* str = get_attr("width");
	if (str)
		map_to_dimension_property(_width_, str);

	str = get_attr("height");
	if (str)
		map_to_dimension_property(_height_, str);
}

void litehtml::el_image::draw(uint_ptr hdc, pixel_t x, pixel_t y, const position *clip, const std::shared_ptr<render_item> &ri)
{
	html_tag::draw(hdc, x, y, clip, ri);
	if (m_alt_shown) return;
	position pos = ri->pos();
	pos.x += x;
	pos.y += y;
	pos.round();

	// draw image as background
	if(pos.does_intersect(clip))
	{
		if (pos.width > 0 && pos.height > 0)
		{
			background_layer layer;
			layer.clip_box = pos;
			layer.origin_box = pos;
			layer.border_box = pos;
			layer.border_box += ri->get_paddings();
			layer.border_box += ri->get_borders();
			layer.repeat = background_repeat_no_repeat;
			layer.border_radius = css().get_borders().radius.calc_percents(layer.border_box.width, layer.border_box.height);
			get_document()->container()->draw_image(hdc, layer, m_src, {});
		}
	}
}

void litehtml::el_image::compute_styles(bool recursive)
{
	html_tag::compute_styles(recursive);

	// Hyperbox: an image the page can never have (a part the host does not supply) shows its alt
	// text in its place, as an inline of that text (HTML, 4.8.4.4.5: the element represents the
	// text given by alt), as browsers do; without alt text it shows nothing.
	if (!m_alt_shown && !m_src.empty() && get_document()->container()->image_missing(m_src.c_str(), nullptr))
	{
		const char* alt = get_attr("alt");
		if (alt && *alt)
		{
			m_alt_shown = true;
			const document::ptr doc = get_document();
			doc->container()->split_text(alt,
				[this, &doc](const char* text) { appendChild(std::make_shared<el_text>(text, doc)); },
				[this, &doc](const char* text) { appendChild(std::make_shared<el_space>(text, doc)); });
		}
	}
	if (m_alt_shown)
	{
		// The text is an inline, unless the page makes the image a block of its own.
		if (m_css.get_display() == display_inline_block) m_css.set_display(display_inline);
		for (const auto& child : m_children) child->compute_styles();
		return;
	}

	if(!m_src.empty())
	{
		if(!css().get_height().is_predefined() && !css().get_width().is_predefined())
		{
			get_document()->container()->load_image(m_src.c_str(), nullptr, true);
		} else
		{
			get_document()->container()->load_image(m_src.c_str(), nullptr, false);
		}
	}
}

litehtml::string litehtml::el_image::dump_get_name()
{
	return "img src=\"" + m_src + "\"";
}

std::shared_ptr<litehtml::render_item> litehtml::el_image::create_render_item(const std::shared_ptr<render_item>& parent_ri)
{
	if (m_alt_shown) return html_tag::create_render_item(parent_ri);
	auto ret = std::make_shared<render_item_image>(shared_from_this());
	ret->parent(parent_ri);
	return ret;
}