# 给 Runner.xcodeproj 加上 iOS 屏幕共享用的 ReplayKit 广播上传扩展（VocBroadcast，第 100 项）。
# 只在 GitHub Actions 的 Mac 上编 iOS 之前运行（用 CocoaPods 带的 xcodeproj），改动不提交；已经加过就什么都不做。
require 'xcodeproj'

proj = Xcodeproj::Project.open(File.join(__dir__, 'Runner.xcodeproj'))
if proj.targets.any? { |t| t.name == 'VocBroadcast' }
  puts 'VocBroadcast 已经在了'
  exit 0
end
app = proj.targets.find { |t| t.name == 'Runner' }

ext = proj.new_target(:app_extension, 'VocBroadcast', :ios, '15.0', nil, :swift)
group = proj.main_group.new_group('VocBroadcast', 'VocBroadcast')
src = group.new_file('SampleHandler.swift')
group.new_file('Info.plist')
ext.add_file_references([src])
ext.add_system_frameworks(%w[ReplayKit VideoToolbox CoreMedia CoreVideo])

ext.build_configurations.each do |c|
  s = c.build_settings
  s['PRODUCT_BUNDLE_IDENTIFIER'] = 'io.github.xymyswl.voc.broadcast'
  s['PRODUCT_NAME'] = '$(TARGET_NAME)'
  s['INFOPLIST_FILE'] = 'VocBroadcast/Info.plist'
  s['GENERATE_INFOPLIST_FILE'] = 'NO'
  s['SWIFT_VERSION'] = '5.0'
  s['IPHONEOS_DEPLOYMENT_TARGET'] = '15.0'
  s['TARGETED_DEVICE_FAMILY'] = '1,2'
  s['SKIP_INSTALL'] = 'YES'
  s['MARKETING_VERSION'] = '1.0'
  s['CURRENT_PROJECT_VERSION'] = '1'
  s['LD_RUNPATH_SEARCH_PATHS'] = ['$(inherited)', '@executable_path/Frameworks', '@executable_path/../../Frameworks']
  s['APPLICATION_EXTENSION_API_ONLY'] = 'YES'
end
# Runner 有 Profile 配置，扩展也要有（按 Release）
release = ext.build_configurations.find { |c| c.name == 'Release' }
unless ext.build_configurations.any? { |c| c.name == 'Profile' }
  prof = proj.new(Xcodeproj::Project::Object::XCBuildConfiguration)
  prof.name = 'Profile'
  prof.build_settings = release.build_settings.dup
  ext.build_configuration_list.build_configurations << prof
end

app.add_dependency(ext)
embed = app.new_copy_files_build_phase('Embed App Extensions')
embed.symbol_dst_subfolder_spec = :plug_ins
bf = embed.add_file_reference(ext.product_reference, true)
bf.settings = { 'ATTRIBUTES' => ['RemoveHeadersOnCopy'] }
# 放到 Flutter 的「Thin Binary」脚本之前，否则 Xcode 报「Cycle inside Runner」
app.build_phases.delete(embed)
thin = app.build_phases.index { |ph| ph.respond_to?(:name) && ph.name == 'Thin Binary' }
app.build_phases.insert(thin || app.build_phases.size, embed)

proj.save
puts '已加上 VocBroadcast 扩展'
