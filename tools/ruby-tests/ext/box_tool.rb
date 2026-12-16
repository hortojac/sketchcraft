# The way many extensions work: click two corners, a form asks for the height in the middle of the click, and the
# box is built. Draws the rectangle as it goes, shows its width in the Measurements box, remembers the last height
# (write_default) and counts its boxes in the model (an attribute).
module SCFixtures
  class BoxTool
    def activate
      @pts = []
      @at = nil
      Sketchup.status_text = 'Click the first corner'
      Sketchup.vcb_label = 'Width'
    end

    def deactivate(view); view.invalidate; end

    def onMouseMove(flags, x, y, view)
      @ip ||= Sketchup::InputPoint.new
      @ip.pick(view, x, y)
      @at = @ip.position
      Sketchup.vcb_value = (@at.x - @pts[0].x).abs.round.to_s if @pts.length == 1
      view.invalidate
    end

    def onLButtonDown(flags, x, y, view)
      @pts << @at
      Sketchup.status_text = 'Click the opposite corner'
      return if @pts.length < 2
      build(view.model)
    end

    def onCancel(reason, view)
      @pts = []
      Sketchup.status_text = 'Click the first corner'
    end

    def build(model)
      a, b = @pts
      last = Sketchup.read_default('SCBox', 'height', 10.0)
      res = UI.inputbox(['Height'], [last], 'Box')
      @pts = []
      Sketchup.status_text = 'Click the first corner'
      return unless res
      Sketchup.write_default('SCBox', 'height', res[0])
      model.start_operation('Box', true)
      g = model.active_entities.add_group
      f = g.entities.add_face([a.x, a.y, 0], [b.x, a.y, 0], [b.x, b.y, 0], [a.x, b.y, 0])
      f.pushpull(-res[0])
      n = model.get_attribute('SCBox', 'count', 0) + 1
      model.set_attribute('SCBox', 'count', n)
      g.name = "Box #{n}"
      model.commit_operation
    end

    def draw(view)
      return unless @pts.length == 1 && @at
      a, b = @pts[0], @at
      view.drawing_color = 'red'
      view.draw(GL_LINE_LOOP, [a, [b.x, a.y, 0], b, [a.x, b.y, 0]])
      view.draw_points(a, 10)
    end
  end
end

UI.menu('Plugins').add_item('Box by two corners') do
  Sketchup.active_model.select_tool(SCFixtures::BoxTool.new)
end

# says what it can see of the model: for checking that a tool reads it again after a change
UI.menu('Plugins').add_item('Count on click') do
  t = Object.new
  def t.onLButtonDown(_f, _x, _y, view)
    m = Sketchup.active_model
    e = m.entities.to_a
    Sketchup.status_text = "#{e.grep(Sketchup::Face).length} faces, #{e.grep(Sketchup::Group).length} groups"
    m.entities.add_face([0, 0, 0], [10, 0, 0], [10, 10, 0]) if e.empty?
  end
  Sketchup.active_model.select_tool(t)
end
