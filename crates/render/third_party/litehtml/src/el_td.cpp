#include "html.h"
#include "el_td.h"
#include "document.h"

namespace litehtml
{

el_td::el_td(const shared_ptr<document>& doc) : html_tag(doc)
{
}

void el_td::parse_attributes()
{
	// Hyperbox: the table's cellpadding attribute pads its own cells (not a nested table's), as a
	// presentational hint under the author's CSS. litehtml had no cellpadding at all.
	for (auto el = parent(); el; el = el->parent())
	{
		if (el->tag() == _table_)
		{
			if (const char* padding = el->get_attr("cellpadding"))
			{
				map_to_dimension_property(_padding_, padding);
			}
			break;
		}
	}
	// Hyperbox: `nowrap` keeps the cell's text on one line.
	if (get_attr("nowrap"))
	{
		m_style.add_property(_white_space_, "nowrap");
	}

	// https://html.spec.whatwg.org/multipage/rendering.html#tables-2:attr-tdth-width
	const char* str = get_attr("width");
	if (str)
		map_to_dimension_property_ignoring_zero(_width_, str);

	// https://html.spec.whatwg.org/multipage/rendering.html#tables-2:attr-tdth-height
	str = get_attr("height");
	if (str)
		map_to_dimension_property_ignoring_zero(_height_, str);

	// https://html.spec.whatwg.org/multipage/rendering.html#tables-2:attr-background
	str = get_attr("background");
	if(str)
	{
		string url = "url('";
		url += str;
		url += "')";
		m_style.add_property(_background_image_, url);
	}

	str = get_attr("bgcolor");
	if (str)
	{
		m_style.add_property(_background_color_, str, "", false, get_document()->container());
	}

	str = get_attr("align");
	if(str)
	{
		// Hyperbox: align=center is the legacy centering (see text_align_legacy_center).
		m_style.add_property(_text_align_, t_strcasecmp(str, "center") == 0 ? "-webkit-center" : str);
	}

	str = get_attr("valign");
	if(str)
	{
		m_style.add_property(_vertical_align_, str);
	}

	html_tag::parse_attributes();
}

} // namespace litehtml