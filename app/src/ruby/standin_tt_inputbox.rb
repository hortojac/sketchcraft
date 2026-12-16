# TT_Lib²'s form is a web page in a window of its own. Here its questions are asked in a SketchCraft form instead.
# Added after TT_Lib2/inputbox.rb. Written for SketchCraft.
class TT::GUI::Inputbox
  def prompt(&block)
    ask = ->(v) { v == true ? "Yes" : v == false ? "No" : v.to_s }
    pick = lambda do |c|
      next "Yes|No" if c[:value] == true || c[:value] == false
      o = c[:options]
      o ? (o.is_a?(Hash) ? o.keys : o.to_a).join("|") : ""
    end
    got = UI.inputbox(@ib_controls.map { |c| c[:label] }, @ib_controls.map { |c| ask.(c[:value]) }, @ib_controls.map(&pick), @html_options[:title] || "Input")
    return block && block.call(nil) unless got
    values = {}
    @ib_controls.each_with_index do |c, i|
      v = got[i]
      was = c[:value]
      v = v == "Yes" if was == true || was == false
      v = v.to_f if was.is_a?(Numeric)
      v = v.to_sym if was.is_a?(Symbol) && !was.is_a?(String)
      c[:value] = values[c[:key]] = v
      @defaults[c[:label]] = v if @defaults && !c[:no_save]
    end
    block ? block.call(values) : values
  end
end
