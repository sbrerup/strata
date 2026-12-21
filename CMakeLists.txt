cmake_minimum_required(VERSION 3.20)
project(Strata VERSION 2.0 LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 20)
find_package(Qt6 REQUIRED COMPONENTS Widgets OpenGLWidgets Svg Test Network)
find_package(ZLIB REQUIRED)
find_package(PkgConfig REQUIRED)
pkg_check_modules(ZIP REQUIRED IMPORTED_TARGET libzip)
add_executable(strata
    src/play.cpp src/playfeedback.cpp src/player.cpp src/buildplacement.cpp src/buildinventory.cpp
    tests/play.cpp tests/player.cpp tests/buildplacement.cpp tests/buildinventory.cpp
    src/assistschema.cpp src/assistops.cpp src/assistread.cpp src/assistagent.cpp src/assistcli.cpp src/assistlive.cpp
    src/assist.cpp src/assistrender.cpp src/assistpanel.cpp src/assistplanner.cpp src/assistgen.cpp src/assistmcp.cpp src/assistcodex.cpp
    tests/assist.cpp tests/assistlive.cpp tests/assistplanner.cpp tests/assistgen.cpp tests/assistcodex.cpp
    src/style.cpp tests/style.cpp
    src/district.cpp tests/district.cpp
    src/reconcile.cpp src/installed.cpp tests/reconcile.cpp
    src/team.cpp tests/team.cpp
    src/terrain.cpp tests/terrain.cpp
    src/alternatives.cpp tests/alternatives.cpp
    src/architecture.cpp src/revisions.cpp src/phases.cpp src/manifest.cpp src/furnishings.cpp
    src/site.cpp src/modeling.cpp
    src/components.cpp src/details.cpp src/detailpanel.cpp src/intent.cpp
    src/world.cpp src/nbt.cpp src/formats.cpp src/parts.cpp src/blocks.cpp src/sample.cpp
    src/view.cpp src/placementaudio.cpp src/feedback.cpp src/tools.cpp src/icons.cpp src/main.cpp
    src/guide.cpp src/tiles.cpp src/editor.cpp src/recovery.cpp src/partspanel.cpp src/planning.cpp
    src/palettes.cpp src/viaduct.cpp src/tutorial.cpp
    src/placement.cpp src/layers.cpp src/mix.cpp src/radial.cpp
    tests/tutorialRoom.cpp tests/tutorialShop.cpp tests/tutorialRoof.cpp
    tests/paste.cpp tests/trials.cpp tests/rebuild.cpp tests/architecture.cpp tests/revisions.cpp tests/phases.cpp
    tests/site.cpp tests/modeling.cpp
    tests/components.cpp tests/details.cpp tests/detailpanel.cpp tests/inspector.cpp tests/intent.cpp
    tests/checks.cpp tests/gui.cpp tests/ux.cpp tests/states.cpp tests/oracle.cpp tests/planning.cpp tests/parts.cpp tests/workplanes.cpp
    tests/workflow.cpp tests/editorSafety.cpp tests/recovery.cpp tests/formatguards.cpp
    tests/palettes.cpp tests/viaduct.cpp
    tests/placement.cpp tests/mill.cpp tests/mix.cpp tests/radial.cpp tests/layers.cpp)
target_link_libraries(strata PRIVATE Qt6::Widgets Qt6::OpenGLWidgets Qt6::Svg Qt6::Test Qt6::Network PkgConfig::ZIP ZLIB::ZLIB)
target_include_directories(strata PRIVATE src)
target_precompile_headers(strata PRIVATE <QtWidgets> <glm/glm.hpp> <unordered_map> <unordered_set>)
target_compile_options(strata PRIVATE $<$<COMPILE_LANGUAGE:CXX>:-Wall;-Wextra>)
enable_testing()
add_test(NAME checks COMMAND strata -platform offscreen --test)
add_test(NAME workflow COMMAND strata -platform offscreen --test-editor)
add_test(NAME assistlive COMMAND strata -platform offscreen --test-live)
set_tests_properties(assistlive PROPERTIES ENVIRONMENT "QT_QPA_PLATFORMTHEME=none" SKIP_RETURN_CODE 77 TIMEOUT 30)
if(WIN32)
    # Windows programs keep their libraries beside them. Copy those now, so that
    # build/strata and every test run without MSYS2 on PATH.
    configure_file(windows/strata.rc.in strata.rc @ONLY)
    target_sources(strata PRIVATE "${CMAKE_CURRENT_BINARY_DIR}/strata.rc")
    set(DEPLOY "${CMAKE_CURRENT_SOURCE_DIR}/windows/deploy.cmake")
    set(QT_DLLS "${QT6_INSTALL_PREFIX}/${QT6_INSTALL_BINS}")
    set(QT_PLUGINS "${QT6_INSTALL_PREFIX}/${QT6_INSTALL_PLUGINS}")
    add_custom_command(TARGET strata POST_BUILD VERBATIM COMMAND "${CMAKE_COMMAND}"
        "-DPROGRAM=$<TARGET_FILE:strata>" "-DFOLDER=$<TARGET_FILE_DIR:strata>" "-DLIBRARIES=${QT_DLLS}"
        "-DPLUGINS=${QT_PLUGINS}" "-DOBJDUMP=${CMAKE_OBJDUMP}" -P "${DEPLOY}")
    install(TARGETS strata DESTINATION .)
    install(CODE "set(PROGRAM \"$<TARGET_FILE:strata>\")
set(FOLDER \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}\")
set(LIBRARIES \"${QT_DLLS}\")
set(PLUGINS \"${QT_PLUGINS}\")
set(OBJDUMP \"${CMAKE_OBJDUMP}\")
include(\"${DEPLOY}\")")
    install(DIRECTORY skills/strata DESTINATION skills)
else()
    install(TARGETS strata DESTINATION bin)
    install(DIRECTORY skills/strata DESTINATION share/strata/skills)
    configure_file(strata.desktop.in strata.desktop @ONLY)
    install(FILES "${CMAKE_CURRENT_BINARY_DIR}/strata.desktop" DESTINATION share/applications)
    install(FILES src/strata.svg DESTINATION share/icons/hicolor/scalable/apps)
endif()
qt_add_resources(strata lessons PREFIX "/" FILES TUTORIAL.md
    tutorial/room.png tutorial/bounds.png tutorial/shell.png tutorial/cottage.png tutorial/replace.png
    tutorial/review.png tutorial/oak.png tutorial/shop.png tutorial/display.png tutorial/stock.png
    tutorial/night.png tutorial/bakery.png tutorial/crews.png tutorial/access.png tutorial/route.png)
qt_add_resources(strata registry PREFIX "/" FILES src/registry.json src/items.json src/support.json src/up.svg src/down.svg src/checked.svg
    "examples/Gabled Cottage.strata" "trials/waterfront.strata" "trials/shop.strata"
    "trials/courtyard.strata" "examples/Suncrest Viaduct.strata" "examples/Furnished Shop.strata"
    "examples/Assist Castle.strata" "examples/Four Lanterns Court.strata"
    "examples/Lantern Walk.plan.json" "examples/Four Lanterns Court.plan.json" "examples/East Counter.plan.json")
set_tests_properties(checks workflow PROPERTIES ENVIRONMENT "QT_QPA_PLATFORMTHEME=none" TIMEOUT 60)
if(CMAKE_BUILD_TYPE STREQUAL "Debug")
    # The unoptimized, instrumented district replays can exceed a minute.
    set_tests_properties(workflow PROPERTIES TIMEOUT 300)
endif()
find_program(NODE_EXECUTABLE node)
if(NODE_EXECUTABLE)
    add_test(NAME assistcodex COMMAND strata -platform offscreen --test-codex
             "${CMAKE_CURRENT_SOURCE_DIR}/tests/codexfixture.js" "${NODE_EXECUTABLE}")
    set_tests_properties(assistcodex PROPERTIES ENVIRONMENT "QT_QPA_PLATFORMTHEME=none" TIMEOUT 30)
    add_test(NAME assisttrials COMMAND "${NODE_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/tests/assisttrials.js" $<TARGET_FILE:strata>)
    add_test(NAME assistmcp COMMAND "${NODE_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/tests/assistmcp.js" $<TARGET_FILE:strata>)
    add_test(NAME assistagent COMMAND "${NODE_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/tests/assistagent.js" $<TARGET_FILE:strata>)
    add_test(NAME assistcommands COMMAND "${NODE_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/tests/assistcommands.js" $<TARGET_FILE:strata>)
    set_tests_properties(assistagent assistcommands PROPERTIES TIMEOUT 90)
    set_tests_properties(assistmcp PROPERTIES WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}" TIMEOUT 60)
    add_test(NAME trials COMMAND "${NODE_EXECUTABLE}" "${CMAKE_CURRENT_SOURCE_DIR}/tests/trials.js")
endif()

option(STRATA_AUDIO "Enable optional SDL3 placement sounds" ON)
if(STRATA_AUDIO)
    pkg_check_modules(SDL3 QUIET IMPORTED_TARGET sdl3>=3.2)
    if(SDL3_FOUND)
        if(WIN32)
            # SDL's package asks for a windowed program. PowerShell does not wait for
            # those or show their output. strata.manifest keeps the console away.
            set_target_properties(PkgConfig::SDL3 PROPERTIES INTERFACE_LINK_OPTIONS "")
        endif()
        target_link_libraries(strata PRIVATE PkgConfig::SDL3)
        set_source_files_properties(src/placementaudio.cpp PROPERTIES COMPILE_DEFINITIONS STRATA_AUDIO
                                    SKIP_PRECOMPILE_HEADERS ON)
    endif()
endif()
