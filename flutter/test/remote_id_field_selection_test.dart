import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/formatter/id_formatter.dart';
import 'package:flutter_test/flutter_test.dart';

/// Same wiring as the remote ID field: every rebuild of the page (for example
/// when the online state of the suggested peers arrives) writes the ID back to
/// the field's controller.
class _RemoteIdField extends StatefulWidget {
  const _RemoteIdField({Key? key}) : super(key: key);

  @override
  State<_RemoteIdField> createState() => _RemoteIdFieldState();
}

class _RemoteIdFieldState extends State<_RemoteIdField> {
  final idController = IDTextEditingController();
  final fieldController = TextEditingController();
  final focusNode = FocusNode();

  void rebuild([VoidCallback? change]) => setState(change ?? () {});

  @override
  void dispose() {
    idController.dispose();
    fieldController.dispose();
    focusNode.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => RawAutocomplete<String>(
        focusNode: focusNode,
        textEditingController: fieldController,
        optionsBuilder: (_) => const [],
        optionsViewBuilder: (_, __, ___) => const SizedBox.shrink(),
        fieldViewBuilder: (_, controller, focusNode, __) {
          updateTextAndPreserveSelection(controller, idController.text);
          return TextField(
            controller: controller,
            focusNode: focusNode,
            inputFormatters: [IDTextInputFormatter()],
            onChanged: (v) => idController.id = v,
          );
        },
      );
}

void main() {
  final desktop = TargetPlatformVariant.desktop();

  Future<_RemoteIdFieldState> pumpField(WidgetTester tester) async {
    await tester.pumpWidget(
        const MaterialApp(home: Scaffold(body: _RemoteIdField())));
    final state =
        tester.state<_RemoteIdFieldState>(find.byType(_RemoteIdField));
    state.focusNode.requestFocus();
    await tester.pump();
    return state;
  }

  testWidgets('a rebuild while typing does not select the typed ID',
      (tester) async {
    final state = await pumpField(tester);
    await tester.enterText(find.byType(TextField), '12');

    state.rebuild();
    await tester.pump();

    expect(state.fieldController.text, '12');
    expect(state.fieldController.selection,
        const TextSelection.collapsed(offset: 2));
  }, variant: desktop);

  testWidgets('a rebuild keeps the caret and a partial selection',
      (tester) async {
    final state = await pumpField(tester);
    await tester.enterText(find.byType(TextField), '123456');

    for (final selection in const [
      TextSelection.collapsed(offset: 1),
      TextSelection(baseOffset: 1, extentOffset: 3),
    ]) {
      state.fieldController.selection = selection;
      state.rebuild();
      await tester.pump();
      expect(state.fieldController.selection, selection);
    }
  }, variant: desktop);

  testWidgets('an ID filled in by the app is selected for replacement',
      (tester) async {
    final state = await pumpField(tester);

    state.rebuild(() => state.idController.id = '123456789');
    await tester.pump();

    expect(state.fieldController.text, '123 456 789');
    expect(state.fieldController.selection,
        const TextSelection(baseOffset: 0, extentOffset: 11));
  }, variant: desktop);
}
