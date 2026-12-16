# Edits what is already in the model: edges erased, faces merged across them, stray lines taken out. Its helpers are in
# an extension of their own, edge_lib.rb. (A test fixture.)
require "sketchup.rb"
require "Edge_Lib"

module EdgeTools
  def self.count(model)
    faces = edges = 0
    EdgeLib.each_entities(model) do |ents|
      faces += ents.grep(Sketchup::Face).length
      edges += ents.grep(Sketchup::Edge).length
    end
    "#{faces} faces, #{edges} edges"
  end

  def self.run(name)
    model = Sketchup.active_model
    model.start_operation(name, true)
    yield model
    model.commit_operation
    puts count(model)
  end

  def self.merge
    run("Merge flat faces") do |model|
      EdgeLib.each_entities(model) do |ents|
        ents.grep(Sketchup::Edge).each { |e| e.erase! if e.valid? && EdgeLib.between_flat_faces?(e) }
      end
    end
  end

  def self.stray
    run("Erase stray lines") do |model|
      EdgeLib.each_entities(model) { |ents| ents.erase_entities(ents.grep(Sketchup::Edge).select { |e| e.faces.empty? }) }
    end
  end

  def self.selected
    run("Erase selected") { |model| model.selection.to_a.each { |e| e.erase! if e.valid? } }
  end

  # erases at random: what the script counts afterwards has to be what the model then has
  def self.random
    seed = Sketchup.active_model.entities.grep(Sketchup::Edge).length * 977 + 13
    pick = lambda do |list|
      seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648
      list[(seed / 65_536).to_i % list.length]
    end
    run("Random edits") do |model|
      homes = []
      EdgeLib.each_entities(model) { |ents| homes << ents }
      8.times do |i|
        ents = pick.(homes)
        edges = ents.grep(Sketchup::Edge)
        next if edges.empty?
        i % 3 == 0 ? ents.erase_entities(Array.new(3) { pick.(edges) }) : pick.(edges).erase!
      end
    end
  end

  unless file_loaded?(__FILE__)
    menu = UI.menu("Plugins").add_submenu("Edge tools")
    menu.add_item("Merge flat faces") { merge }
    menu.add_item("Erase stray lines") { stray }
    menu.add_item("Erase selected") { selected }
    menu.add_item("Random edits") { random }
    file_loaded(__FILE__)
  end
end
