/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

#![expect(unsafe_code)]

use std::borrow::Cow;
use std::marker::PhantomData;
use std::ops::Range;
use std::ptr;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use js::context::{JSContext, NoGC};
use js::jsapi::{
    GetArrayBufferByteLength, GetArrayBufferMaybeSharedLengthAndData,
    GetArrayBufferViewLengthAndData, Heap, IsArrayBufferObject, IsDetachedArrayBufferObject,
    JS_GetArrayBufferViewByteLength, JS_GetArrayBufferViewByteOffset, JS_GetArrayBufferViewType,
    JS_GetTypedArrayLength, JS_IsArrayBufferViewObject, JS_IsTypedArrayObject, JSObject, JSTracer, Type, UnwrapArrayBufferMaybeShared,
    UnwrapArrayBufferView,
};
use js::jsval::{ObjectValue, UndefinedValue};
use js::rust::wrappers2::{
    ArrayBufferClone, ArrayBufferCopyData, DetachArrayBuffer, HasDefinedArrayBufferDetachKey,
    JS_ClearPendingException, JS_GetArrayBufferViewBuffer, JS_GetPendingException,
    JS_NewBigInt64ArrayWithBuffer, JS_NewBigUint64ArrayWithBuffer, JS_NewDataView,
    JS_NewFloat16ArrayWithBuffer, JS_NewFloat32ArrayWithBuffer, JS_NewFloat64ArrayWithBuffer,
    JS_NewInt8ArrayWithBuffer, JS_NewInt16ArrayWithBuffer, JS_NewInt32ArrayWithBuffer,
    JS_NewUint8ArrayWithBuffer, JS_NewUint8ClampedArrayWithBuffer, JS_NewUint16ArrayWithBuffer,
    JS_NewUint32ArrayWithBuffer, NewArrayBuffer, NewArrayBufferWithContents,
    StealArrayBufferContents,
};
use js::conversions::ToJSValConvertible;
use js::rust::{
    CustomAutoRooterGuard, CustomTrace, Handle, MutableHandleObject,
    MutableHandleValue as SafeMutableHandleValue, Trace,
};
use js::typedarray::{
    ArrayBufferU8, ArrayBufferViewU8, CreateWith, Float32, Int32, JSObjectStorage, TypedArray,
    TypedArrayElement, TypedArrayElementCreator, Uint8, Uint32,
};

use crate::codegen::GenericUnionTypes::{
    ArrayBufferViewOrArrayBuffer, MaybeSharedArrayBufferViewOrMaybeSharedArrayBuffer,
};
use crate::error::{Error, Fallible};
use crate::trace::RootedTraceableBox;

pub(crate) type RootedTypedArray<T> = RootedTraceableBox<TypedArray<T, Box<Heap<*mut JSObject>>>>;

/// Represents a `BufferSource` as defined in the WebIDL specification.
///
/// A `BufferSource` is either an `ArrayBuffer` or an `ArrayBufferView`, which
/// provides a view onto an `ArrayBuffer`.
///
/// See: <https://webidl.spec.whatwg.org/#BufferSource>
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
pub(crate) enum BufferSource {
    /// Represents an `ArrayBufferView` (e.g., `Uint8Array`, `DataView`).
    /// See: <https://webidl.spec.whatwg.org/#ArrayBufferView>
    ArrayBufferView(Box<Heap<*mut JSObject>>),

    /// Represents an `ArrayBuffer`, a fixed-length binary data buffer.
    /// See: <https://webidl.spec.whatwg.org/#idl-ArrayBuffer>
    ArrayBuffer(Box<Heap<*mut JSObject>>),
}

impl Clone for BufferSource {
    fn clone(&self) -> Self {
        match self {
            BufferSource::ArrayBufferView(heap) => {
                BufferSource::ArrayBufferView(Heap::boxed(heap.get()))
            },
            BufferSource::ArrayBuffer(heap) => BufferSource::ArrayBuffer(Heap::boxed(heap.get())),
        }
    }
}

pub enum ArrayBufferViewOrArrayBufferRef<'a> {
    ArrayBufferView(&'a RootedTypedArray<ArrayBufferViewU8>),
    ArrayBuffer(&'a RootedTypedArray<ArrayBufferU8>),
}

impl<'a> From<&'a RootedTypedArray<ArrayBufferViewU8>> for ArrayBufferViewOrArrayBufferRef<'a> {
    fn from(view: &'a RootedTypedArray<ArrayBufferViewU8>) -> Self {
        ArrayBufferViewOrArrayBufferRef::ArrayBufferView(view)
    }
}

impl<'a> From<&'a RootedTypedArray<ArrayBufferU8>> for ArrayBufferViewOrArrayBufferRef<'a> {
    fn from(buffer: &'a RootedTypedArray<ArrayBufferU8>) -> Self {
        ArrayBufferViewOrArrayBufferRef::ArrayBuffer(buffer)
    }
}

impl<'a> From<&'a ArrayBufferViewOrArrayBuffer> for ArrayBufferViewOrArrayBufferRef<'a> {
    fn from(view_or_buffer: &'a ArrayBufferViewOrArrayBuffer) -> Self {
        match view_or_buffer {
            ArrayBufferViewOrArrayBuffer::ArrayBufferView(view) => {
                ArrayBufferViewOrArrayBufferRef::ArrayBufferView(view)
            },
            ArrayBufferViewOrArrayBuffer::ArrayBuffer(buffer) => {
                ArrayBufferViewOrArrayBufferRef::ArrayBuffer(buffer)
            },
        }
    }
}

/// <https://webidl.spec.whatwg.org/#dfn-get-buffer-source-copy>
///
/// Spec steps and how they're covered:
///
/// - **Convert to JS value**: Handled by WebIDL bindings before this function
///   receives the typed `ArrayBufferViewOrArrayBuffer` union.
///
/// - **ArrayBufferView offset/length**: `view.to_vec()` (mozjs) calls
///   `GetArrayBufferViewLengthAndData`, which respects the view's
///   `[[ByteOffset]]` and `[[ByteLength]]` — only the viewed bytes are copied.
///
/// - **ArrayBuffer**: `buffer.to_vec()` (mozjs) calls
///   `GetArrayBufferLengthAndData`, copying the entire buffer contents.
///
/// - **Detached buffer**: When a buffer is detached, SpiderMonkey's
///   `GetArrayBuffer(LengthAndData|ViewLengthAndData)` returns a null pointer
///   and zero length. `to_vec()` thus produces an empty `Vec<u8>`.
///
/// - **SharedArrayBuffer**: Not applicable — `ArrayBufferViewOrArrayBuffer`
///   does not include a SharedArrayBuffer variant.
pub fn get_buffer_source_copy(source: ArrayBufferViewOrArrayBufferRef<'_>) -> Vec<u8> {
    match source {
        ArrayBufferViewOrArrayBufferRef::ArrayBufferView(view) => view.to_vec(),
        ArrayBufferViewOrArrayBufferRef::ArrayBuffer(buffer) => buffer.to_vec(),
    }
    .unwrap_or(vec![])
}

/// Returns a slice referencing the bytes in the buffer source, without copying.
///
/// Use this instead of [`get_buffer_source_copy`] when the data is consumed
/// synchronously — it avoids the allocation of a `Vec<u8>`.
pub fn get_buffer_source_slice<'a>(
    source: &'a ArrayBufferViewOrArrayBuffer,
    no_gc: &'a NoGC,
) -> &'a [u8] {
    match source {
        ArrayBufferViewOrArrayBuffer::ArrayBufferView(view) => view.as_slice_safe(no_gc),
        ArrayBufferViewOrArrayBuffer::ArrayBuffer(buffer) => buffer.as_slice_safe(no_gc),
    }
    .unwrap_or(&[])
}

pub fn create_heap_buffer_source_with_length<T>(
    cx: &mut JSContext,
    len: u32,
) -> Fallible<RootedTraceableBox<HeapBufferSource<T>>>
where
    T: TypedArrayElement + TypedArrayElementCreator + 'static,
    T::Element: Clone + Copy,
{
    rooted!(&in(cx) let mut array = ptr::null_mut::<JSObject>());
    let typed_array_result =
        create_buffer_source_with_length::<T>(cx, len as usize, array.handle_mut());
    if typed_array_result.is_err() {
        return Err(Error::JSFailed);
    }

    Ok(RootedTraceableBox::new(HeapBufferSource::<T>::new(
        array.handle(),
    )))
}

#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
pub struct HeapBufferSource<T> {
    buffer_source: BufferSource,
    phantom: PhantomData<T>,
}

impl<T> Eq for HeapBufferSource<T> where T: TypedArrayElement {}

impl<T> PartialEq for HeapBufferSource<T>
where
    T: TypedArrayElement,
{
    fn eq(&self, other: &Self) -> bool {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(heap) | BufferSource::ArrayBuffer(heap) => match &other
                .buffer_source
            {
                BufferSource::ArrayBufferView(from_heap) | BufferSource::ArrayBuffer(from_heap) => {
                    std::ptr::eq(heap.get(), from_heap.get())
                },
            },
        }
    }
}

impl<T> Clone for HeapBufferSource<T>
where
    T: TypedArrayElement,
{
    fn clone(&self) -> Self {
        HeapBufferSource {
            buffer_source: self.buffer_source.clone(),
            phantom: PhantomData,
        }
    }
}

impl<T> HeapBufferSource<T>
where
    T: TypedArrayElement,
{
    /// Create a buffer source from a rooted ArrayBuffer or ArrayBufferView.
    pub fn new(object: Handle<*mut JSObject>) -> HeapBufferSource<T> {
        let object = object.get();
        assert!(!object.is_null());

        HeapBufferSource {
            buffer_source: if unsafe { IsArrayBufferObject(object) } {
                BufferSource::ArrayBuffer(Heap::boxed(object))
            } else {
                assert!(unsafe { JS_IsArrayBufferViewObject(object) });
                BufferSource::ArrayBufferView(Heap::boxed(object))
            },
            phantom: PhantomData,
        }
    }

    pub fn from_view(
        cx: &mut JSContext,
        chunk: CustomAutoRooterGuard<TypedArray<T, *mut JSObject>>,
    ) -> RootedTraceableBox<HeapBufferSource<T>> {
        rooted!(&in(cx) let object = unsafe { *chunk.underlying_object() });
        RootedTraceableBox::new(HeapBufferSource::<T>::new(object.handle()))
    }

    #[expect(clippy::should_implement_trait)]
    pub fn default() -> Self {
        HeapBufferSource {
            buffer_source: BufferSource::ArrayBufferView(Heap::boxed(std::ptr::null_mut())),
            phantom: PhantomData,
        }
    }

    pub fn is_initialized(&self) -> bool {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) | BufferSource::ArrayBuffer(buffer) => {
                !buffer.get().is_null()
            },
        }
    }

    #[expect(clippy::result_unit_err)]
    pub fn get_typed_array(&self) -> Result<RootedTypedArray<T>, ()> {
        TypedArray::from(match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) | BufferSource::ArrayBuffer(buffer) => {
                buffer.get()
            },
        })
        .map(RootedTraceableBox::new)
    }

    pub fn get_buffer_view_value(
        &self,
        cx: &mut JSContext,
        mut handle_mut: SafeMutableHandleValue,
    ) {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => {
                rooted!(&in(cx) let value = ObjectValue(buffer.get()));
                handle_mut.set(*value);
            },
            BufferSource::ArrayBuffer(_) => {
                unreachable!("BufferSource::ArrayBuffer does not have a view buffer.")
            },
        }
    }

    pub fn get_array_buffer_view_buffer(
        &self,
        cx: &mut JSContext,
    ) -> RootedTraceableBox<HeapBufferSource<ArrayBufferU8>> {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => unsafe {
                let mut is_shared = false;
                rooted!(&in(cx) let view_buffer =
                         JS_GetArrayBufferViewBuffer(cx, Handle::from_raw(buffer.handle()), &mut is_shared));

                RootedTraceableBox::new(HeapBufferSource::<ArrayBufferU8>::new(
                    view_buffer.handle(),
                ))
            },
            BufferSource::ArrayBuffer(_) => {
                unreachable!("BufferSource::ArrayBuffer does not have a view buffer.")
            },
        }
    }

    /// <https://tc39.es/ecma262/#sec-detacharraybuffer>
    pub fn detach_buffer(&self, cx: &mut JSContext) -> bool {
        assert!(self.is_initialized());
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => {
                let mut is_shared = false;
                unsafe {
                    // assert buffer is an ArrayBuffer view
                    assert!(JS_IsArrayBufferViewObject(*buffer.handle()));
                    rooted!(&in(cx) let view_buffer =
                            JS_GetArrayBufferViewBuffer(cx, Handle::from_raw(buffer.handle()), &mut is_shared));
                    // This buffer is always created unshared
                    debug_assert!(!is_shared);
                    // Detach the ArrayBuffer
                    DetachArrayBuffer(cx, view_buffer.handle())
                }
            },
            BufferSource::ArrayBuffer(buffer) => unsafe {
                DetachArrayBuffer(cx, Handle::from_raw(buffer.handle()))
            },
        }
    }

    pub fn typed_array_to_option(&self) -> Option<RootedTypedArray<T>> {
        if self.is_initialized() {
            self.get_typed_array().ok()
        } else {
            warn!("Buffer not initialized.");
            None
        }
    }

    pub fn is_detached_buffer(&self, cx: &mut JSContext) -> bool {
        assert!(self.is_initialized());
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => {
                let mut is_shared = false;
                unsafe {
                    assert!(JS_IsArrayBufferViewObject(*buffer.handle()));
                    rooted!(&in(cx) let view_buffer =
                            JS_GetArrayBufferViewBuffer(cx, Handle::from_raw(buffer.handle()), &mut is_shared));
                    debug_assert!(!is_shared);
                    IsDetachedArrayBufferObject(*view_buffer.handle())
                }
            },
            BufferSource::ArrayBuffer(buffer) => unsafe {
                IsDetachedArrayBufferObject(*buffer.handle())
            },
        }
    }

    pub fn viewed_buffer_array_byte_length(&self, cx: &mut JSContext) -> usize {
        assert!(self.is_initialized());
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => {
                let mut is_shared = false;
                unsafe {
                    assert!(JS_IsArrayBufferViewObject(*buffer.handle()));
                    rooted!(&in(cx) let view_buffer =
                            JS_GetArrayBufferViewBuffer(cx, Handle::from_raw(buffer.handle()), &mut is_shared));
                    debug_assert!(!is_shared);
                    GetArrayBufferByteLength(*view_buffer.handle())
                }
            },
            BufferSource::ArrayBuffer(buffer) => unsafe {
                GetArrayBufferByteLength(*buffer.handle())
            },
        }
    }

    pub fn byte_length(&self) -> usize {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => unsafe {
                JS_GetArrayBufferViewByteLength(*buffer.handle())
            },
            BufferSource::ArrayBuffer(buffer) => unsafe {
                GetArrayBufferByteLength(*buffer.handle())
            },
        }
    }

    pub fn get_byte_offset(&self) -> usize {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => unsafe {
                JS_GetArrayBufferViewByteOffset(*buffer.handle())
            },
            BufferSource::ArrayBuffer(_) => {
                unreachable!("BufferSource::ArrayBuffer does not have a byte offset.")
            },
        }
    }

    pub fn get_typed_array_length(&self) -> usize {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => unsafe {
                JS_GetTypedArrayLength(*buffer.handle())
            },
            BufferSource::ArrayBuffer(_) => {
                unreachable!("BufferSource::ArrayBuffer does not have a length.")
            },
        }
    }

    /// <https://tc39.es/ecma262/#typedarray>
    pub fn has_typed_array_name(&self) -> bool {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => unsafe {
                JS_IsTypedArrayObject(*buffer.handle())
            },
            BufferSource::ArrayBuffer(_) => false,
        }
    }

    pub fn get_array_buffer_view_type(&self) -> Type {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => unsafe {
                JS_GetArrayBufferViewType(*buffer.handle())
            },
            BufferSource::ArrayBuffer(_) => unreachable!("ArrayBuffer does not have a view type."),
        }
    }

    pub fn is_array_buffer_object(&self) -> bool {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(heap) | BufferSource::ArrayBuffer(heap) => unsafe {
                IsArrayBufferObject(*heap.handle())
            },
        }
    }

    /// <https://tc39.es/ecma262/#sec-clonearraybuffer>
    pub fn clone_array_buffer(
        &self,
        cx: &mut JSContext,
        byte_offset: usize,
        byte_length: usize,
    ) -> Fallible<RootedTraceableBox<HeapBufferSource<ArrayBufferU8>>> {
        let result = match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => {
                let mut is_shared = false;
                rooted!(&in(cx) let view_buffer =
                    unsafe { JS_GetArrayBufferViewBuffer(cx, Handle::from_raw(buffer.handle()), &mut is_shared) });
                debug_assert!(!is_shared);

                unsafe { ArrayBufferClone(cx, view_buffer.handle(), byte_offset, byte_length) }
            },
            BufferSource::ArrayBuffer(buffer) => unsafe {
                ArrayBufferClone(
                    cx,
                    Handle::from_raw(buffer.handle()),
                    byte_offset,
                    byte_length,
                )
            },
        };

        rooted!(&in(cx) let result = result);

        if result.is_null() {
            // Normalize SpiderMonkey failure: consume pending exception and
            // map it to a DOM Error.
            rooted!(&in(cx) let mut _ex = UndefinedValue());
            unsafe {
                // If SpiderMonkey set an exception, clear it so callers see a clean cx.
                if JS_GetPendingException(cx, _ex.handle_mut()) {
                    JS_ClearPendingException(cx);
                }
            }

            Err(Error::Type(c"can't clone array buffer".to_owned()))
        } else {
            Ok(RootedTraceableBox::new(
                HeapBufferSource::<ArrayBufferU8>::new(result.handle()),
            ))
        }
    }
    /// <https://streams.spec.whatwg.org/#abstract-opdef-cloneasuint8array>
    pub fn clone_as_uint8_array(
        &self,
        cx: &mut JSContext,
    ) -> Fallible<RootedTraceableBox<HeapBufferSource<ArrayBufferViewU8>>> {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) => {
                // Assert: O is an Object.
                // Assert: O has an [[ViewedArrayBuffer]] internal slot.
                assert!(unsafe { JS_IsArrayBufferViewObject(*buffer.handle()) });

                // Assert: ! IsDetachedBuffer(O.[[ViewedArrayBuffer]]) is false.
                assert!(!self.is_detached_buffer(cx));

                // Let buffer be ? CloneArrayBuffer(O.[[ViewedArrayBuffer]],
                // O.[[ByteOffset]], O.[[ByteLength]], %ArrayBuffer%).
                let byte_offset = self.get_byte_offset();
                let byte_length = self.byte_length();

                let buffer = self.clone_array_buffer(cx, byte_offset, byte_length)?;

                // Let array be ! Construct(%Uint8Array%, « buffer »).
                // Return array.
                construct_typed_array(cx, &Type::Uint8, &buffer, 0, byte_length as i64)
            },
            BufferSource::ArrayBuffer(_buffer) => {
                unreachable!("BufferSource::ArrayBuffer does not have a view buffer.")
            },
        }
    }

    pub fn is_undefined(&self) -> bool {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) | BufferSource::ArrayBuffer(buffer) => {
                buffer.get().is_null()
            },
        }
    }
}

impl<T> HeapBufferSource<T>
where
    T: TypedArrayElement + TypedArrayElementCreator + 'static,
    T::Element: Clone + Copy,
{
    #[expect(clippy::result_unit_err)]
    pub fn acquire_data(&self, cx: &mut JSContext) -> Result<Vec<T::Element>, ()> {
        assert!(self.is_initialized());

        typedarray!(&in(cx) let array: TypedArray = match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) | BufferSource::ArrayBuffer(buffer)
            => {
                buffer.get()
            },
        });
        let data = if let Ok(array) =
            array as Result<CustomAutoRooterGuard<'_, TypedArray<T, *mut JSObject>>, &mut ()>
        {
            if let Some(data) = array.to_vec() {
                let _ = self.detach_buffer(cx);
                Ok(data)
            } else {
                Err(())
            }
        } else {
            Err(())
        };

        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) | BufferSource::ArrayBuffer(buffer) => {
                buffer.set(ptr::null_mut());
            },
        }
        data
    }

    #[expect(clippy::result_unit_err)]
    pub fn copy_data_to(
        &self,
        cx: &mut JSContext,
        dest: &mut [T::Element],
        source_start: usize,
        source_end: usize,
    ) -> Result<(), ()> {
        assert!(self.is_initialized());
        typedarray!(&in(cx) let array: TypedArray = match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) |  BufferSource::ArrayBuffer(buffer)
            => {
                buffer.get()
            },
        });
        let Ok(array) =
            array as Result<CustomAutoRooterGuard<'_, TypedArray<T, *mut JSObject>>, &mut ()>
        else {
            return Err(());
        };
        let slice = (*array).as_slice_safe(cx.no_gc()).unwrap_or(&[]);
        dest.copy_from_slice(&slice[source_start..source_end]);
        Ok(())
    }

    #[expect(clippy::result_unit_err)]
    pub fn copy_data_from(
        &self,
        cx: &mut JSContext,
        source: CustomAutoRooterGuard<TypedArray<T, *mut JSObject>>,
        dest_start: usize,
        length: usize,
    ) -> Result<(), ()> {
        assert!(self.is_initialized());
        typedarray!(&in(cx) let mut array: TypedArray = match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) | BufferSource::ArrayBuffer(buffer)
            => {
                buffer.get()
            },
        });
        let Ok(mut array) =
            array as Result<CustomAutoRooterGuard<'_, TypedArray<T, *mut JSObject>>, &mut ()>
        else {
            return Err(());
        };
        let slice = (*array).as_mut_slice_safe(cx.no_gc()).unwrap_or(&mut []);
        let (_, dest) = slice.split_at_mut(dest_start);
        let source = source.as_slice_safe(cx.no_gc()).unwrap_or(&[]);
        dest[0..length].copy_from_slice(&source[0..length]);
        Ok(())
    }

    #[expect(clippy::result_unit_err)]
    pub fn set_data(&self, cx: &mut JSContext, data: &[T::Element]) -> Result<(), ()> {
        rooted!(&in(cx) let mut array = ptr::null_mut::<JSObject>());
        let _ = create_buffer_source::<T>(cx, data, array.handle_mut())?;

        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) | BufferSource::ArrayBuffer(buffer) => {
                buffer.set(*array);
            },
        }
        Ok(())
    }

    /// <https://streams.spec.whatwg.org/#abstract-opdef-cancopydatablockbytes>
    // CanCopyDataBlockBytes(descriptorBuffer, destStart, queueBuffer, queueByteOffset, bytesToCopy)
    pub fn can_copy_data_block_bytes(
        &self,
        cx: &mut JSContext,
        to_index: usize,
        from_buffer: &HeapBufferSource<ArrayBufferU8>,
        from_index: usize,
        bytes_to_copy: usize,
    ) -> bool {
        // Assert: toBuffer is an Object.
        // Assert: toBuffer has an [[ArrayBufferData]] internal slot.
        assert!(self.is_array_buffer_object());

        // Assert: fromBuffer is an Object.
        // Assert: fromBuffer has an [[ArrayBufferData]] internal slot.
        assert!(from_buffer.is_array_buffer_object());

        // If toBuffer is fromBuffer, return false.
        match &self.buffer_source {
            BufferSource::ArrayBufferView(heap) | BufferSource::ArrayBuffer(heap) => {
                match &from_buffer.buffer_source {
                    BufferSource::ArrayBufferView(from_heap) |
                    BufferSource::ArrayBuffer(from_heap) => {
                        if std::ptr::eq(heap.get(), from_heap.get()) {
                            return false;
                        }
                    },
                }
            },
        }

        // If ! IsDetachedBuffer(toBuffer) is true, return false.
        if self.is_detached_buffer(cx) {
            return false;
        }

        // If ! IsDetachedBuffer(fromBuffer) is true, return false.
        if from_buffer.is_detached_buffer(cx) {
            return false;
        }

        // If toIndex + count > toBuffer.[[ArrayBufferByteLength]], return false.
        if to_index + bytes_to_copy > self.byte_length() {
            return false;
        }

        // If fromIndex + count > fromBuffer.[[ArrayBufferByteLength]], return false.
        if from_index + bytes_to_copy > from_buffer.byte_length() {
            return false;
        }

        // Return true.
        true
    }

    pub fn copy_data_block_bytes(
        &self,
        cx: &mut JSContext,
        dest_start: usize,
        from_buffer: &HeapBufferSource<ArrayBufferU8>,
        from_byte_offset: usize,
        bytes_to_copy: usize,
    ) -> bool {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(heap) | BufferSource::ArrayBuffer(heap) => unsafe {
                match &from_buffer.buffer_source {
                    BufferSource::ArrayBufferView(from_heap) |
                    BufferSource::ArrayBuffer(from_heap) => ArrayBufferCopyData(
                        cx,
                        Handle::from_raw(heap.handle()),
                        dest_start,
                        Handle::from_raw(from_heap.handle()),
                        from_byte_offset,
                        bytes_to_copy,
                    ),
                }
            },
        }
    }

    /// <https://streams.spec.whatwg.org/#can-transfer-array-buffer>
    pub fn can_transfer_array_buffer(&self, cx: &mut JSContext) -> bool {
        // Assert: O is an Object.
        // Assert: O has an [[ArrayBufferData]] internal slot.
        assert!(self.is_array_buffer_object());

        // If ! IsDetachedBuffer(O) is true, return false.
        if self.is_detached_buffer(cx) {
            return false;
        }

        // If SameValue(O.[[ArrayBufferDetachKey]], undefined) is false, return false.
        // Return true.
        let mut is_defined = false;
        match &self.buffer_source {
            BufferSource::ArrayBufferView(heap) | BufferSource::ArrayBuffer(heap) => unsafe {
                if !HasDefinedArrayBufferDetachKey(
                    cx,
                    Handle::from_raw(heap.handle()),
                    &mut is_defined,
                ) {
                    return false;
                }
            },
        }

        !is_defined
    }

    /// <https://streams.spec.whatwg.org/#transfer-array-buffer>
    pub fn transfer_array_buffer(
        &self,
        cx: &mut JSContext,
    ) -> Fallible<RootedTraceableBox<HeapBufferSource<ArrayBufferU8>>> {
        assert!(self.is_array_buffer_object());

        // Assert: ! IsDetachedBuffer(O) is false.
        assert!(!self.is_detached_buffer(cx));

        // Let arrayBufferByteLength be O.[[ArrayBufferByteLength]].
        // Step 3 (Reordered)
        let buffer_length = self.byte_length();

        // Let arrayBufferData be O.[[ArrayBufferData]].
        // Step 2 (Reordered)
        let buffer_data = match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) | BufferSource::ArrayBuffer(buffer) => unsafe {
                StealArrayBufferContents(cx, Handle::from_raw(buffer.handle()))
            },
        };

        // Perform ? DetachArrayBuffer(O).
        // This will throw an exception if O has an [[ArrayBufferDetachKey]] that is not undefined,
        // such as a WebAssembly.Memory’s buffer. [WASM-JS-API-1]
        if !self.detach_buffer(cx) {
            rooted!(&in(cx) let mut rval = UndefinedValue());
            unsafe {
                assert!(JS_GetPendingException(cx, rval.handle_mut()));
                JS_ClearPendingException(cx)
            };

            Err(Error::Type(c"can't transfer array buffer".to_owned()))
        } else {
            // Return a new ArrayBuffer object, created in the current Realm,
            // whose [[ArrayBufferData]] internal slot value is arrayBufferData and
            // whose [[ArrayBufferByteLength]] internal slot value is arrayBufferByteLength.
            rooted!(&in(cx) let result = unsafe {
                NewArrayBufferWithContents(cx, buffer_length, buffer_data)
            });
            if result.is_null() {
                return Err(Error::JSFailed);
            }
            Ok(RootedTraceableBox::new(
                HeapBufferSource::<ArrayBufferU8>::new(result.handle()),
            ))
        }
    }
}

unsafe impl<T> Trace for HeapBufferSource<T> {
    #[inline]
    unsafe fn trace(&self, tracer: *mut js::jsapi::JSTracer) {
        match &self.buffer_source {
            BufferSource::ArrayBufferView(buffer) | BufferSource::ArrayBuffer(buffer) => {
                unsafe { buffer.trace(tracer) };
            },
        }
    }
}

/// <https://webidl.spec.whatwg.org/#arraybufferview-create>
#[expect(clippy::result_unit_err)]
pub fn create_buffer_source<T>(
    cx: &mut JSContext,
    data: &[T::Element],
    mut dest: MutableHandleObject,
) -> Result<RootedTypedArray<T>, ()>
where
    T: TypedArrayElement + TypedArrayElementCreator,
{
    let res = unsafe {
        TypedArray::<T, *mut JSObject>::create(cx, CreateWith::Slice(data), dest.reborrow())
    };

    if res.is_err() {
        Err(())
    } else {
        TypedArray::from(dest.get()).map(RootedTraceableBox::new)
    }
}

fn create_buffer_source_with_length<T>(
    cx: &mut JSContext,
    len: usize,
    mut dest: MutableHandleObject,
) -> Result<RootedTypedArray<T>, ()>
where
    T: TypedArrayElement + TypedArrayElementCreator,
{
    let res = unsafe {
        TypedArray::<T, *mut JSObject>::create(cx, CreateWith::Length(len), dest.reborrow())
    };

    if res.is_err() {
        Err(())
    } else {
        TypedArray::from(dest.get()).map(RootedTraceableBox::new)
    }
}

pub fn byte_size(byte_type: Type) -> u64 {
    match byte_type {
        Type::Int8 | Type::Uint8 | Type::Uint8Clamped => 1,
        Type::Int16 | Type::Uint16 | Type::Float16 => 2,
        Type::Int32 | Type::Uint32 | Type::Float32 => 4,
        Type::Int64 | Type::Float64 | Type::BigInt64 | Type::BigUint64 => 8,
        Type::Simd128 => 16,
        _ => unreachable!("invalid scalar type"),
    }
}

#[derive(Clone, Eq, JSTraceable, MallocSizeOf, PartialEq)]
pub enum Constructor {
    DataView,
    Name(
        #[ignore_malloc_size_of = "mozjs"]
        #[no_trace]
        Type,
    ),
}

pub fn create_buffer_source_with_constructor(
    cx: &mut JSContext,
    constructor: &Constructor,
    buffer_source: &HeapBufferSource<ArrayBufferU8>,
    byte_offset: usize,
    byte_length: usize,
) -> Fallible<RootedTraceableBox<HeapBufferSource<ArrayBufferViewU8>>> {
    match &buffer_source.buffer_source {
        BufferSource::ArrayBuffer(heap) => match constructor {
            Constructor::DataView => {
                rooted!(&in(cx) let view = unsafe {
                    JS_NewDataView(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    )
                });
                if view.is_null() {
                    return Err(Error::JSFailed);
                }
                Ok(RootedTraceableBox::new(HeapBufferSource::new(
                    view.handle(),
                )))
            },
            Constructor::Name(name_type) => construct_typed_array(
                cx,
                name_type,
                buffer_source,
                byte_offset,
                byte_length as i64,
            ),
        },
        BufferSource::ArrayBufferView(_) => {
            unreachable!("Can not create a new ArrayBufferView from an existing ArrayBufferView");
        },
    }
}

/// Helper function to construct different TypedArray views
fn construct_typed_array(
    cx: &mut JSContext,
    name_type: &Type,
    buffer_source: &HeapBufferSource<ArrayBufferU8>,
    byte_offset: usize,
    byte_length: i64,
) -> Fallible<RootedTraceableBox<HeapBufferSource<ArrayBufferViewU8>>> {
    match &buffer_source.buffer_source {
        BufferSource::ArrayBuffer(heap) => {
            rooted!(&in(cx) let array_view = unsafe {
                match name_type {
                    Type::Int8 => JS_NewInt8ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::Uint8 => JS_NewUint8ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::Uint16 => JS_NewUint16ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::Int16 => JS_NewInt16ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::Int32 => JS_NewInt32ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::Uint32 => JS_NewUint32ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::Float32 => JS_NewFloat32ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::Float64 => JS_NewFloat64ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::Uint8Clamped => JS_NewUint8ClampedArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::BigInt64 => JS_NewBigInt64ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::BigUint64 => JS_NewBigUint64ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::Float16 => JS_NewFloat16ArrayWithBuffer(
                        cx,
                        Handle::from_raw(heap.handle()),
                        byte_offset,
                        byte_length,
                    ),
                    Type::Int64 | Type::Simd128 | Type::MaxTypedArrayViewType => {
                        unreachable!("Invalid TypedArray type")
                    },
                }
            });
            if array_view.is_null() {
                return Err(Error::JSFailed);
            }

            Ok(RootedTraceableBox::new(HeapBufferSource::new(
                array_view.handle(),
            )))
        },
        BufferSource::ArrayBufferView(_) => {
            unreachable!("Can not create a new ArrayBufferView from an existing ArrayBufferView");
        },
    }
}

pub fn create_array_buffer_with_size(
    cx: &mut JSContext,
    size: usize,
) -> Fallible<RootedTraceableBox<HeapBufferSource<ArrayBufferU8>>> {
    rooted!(&in(cx) let result = unsafe { NewArrayBuffer(cx, size) });
    if result.is_null() {
        rooted!(&in(cx) let mut rval = UndefinedValue());
        unsafe {
            assert!(JS_GetPendingException(cx, rval.handle_mut()));
            JS_ClearPendingException(cx)
        };

        Err(Error::Type(c"can't create array buffer".to_owned()))
    } else {
        Ok(RootedTraceableBox::new(
            HeapBufferSource::<ArrayBufferU8>::new(result.handle()),
        ))
    }
}

/// Cambio local de Oxido: si `object` es un `SharedArrayBuffer` o una vista de uno.
pub(crate) fn is_shared_buffer_source(object: *mut JSObject) -> bool {
    // SAFETY: `object` viene de un valor vivo, y ninguna de estas llamadas ejecuta JavaScript.
    unsafe {
        let mut length = 0;
        let mut shared = false;
        let mut data = ptr::null_mut();
        let view = UnwrapArrayBufferView(object);
        if !view.is_null() {
            GetArrayBufferViewLengthAndData(view, &mut length, &mut shared, &mut data);
            return shared;
        }
        let buffer = UnwrapArrayBufferMaybeShared(object);
        if !buffer.is_null() {
            GetArrayBufferMaybeSharedLengthAndData(buffer, &mut length, &mut shared, &mut data);
        }
        shared
    }
}

/// Cambio local de Oxido: los datos de un búfer que puede ser memoria compartida.
///
/// Otros hilos pueden estar escribiendo en ella, así que no se puede ver como `&[T]`: se elige el
/// trozo que hace falta y se copia. Si no es compartida no hay copia. Los programas con hilos pasan
/// vistas de toda su memoria y la posición que interesa, de ahí que leer sea lo último.
pub struct BufferData<'a, T> {
    data: *const T,
    length: usize,
    shared: bool,
    lifetime: PhantomData<&'a [T]>,
}

impl<T> Clone for BufferData<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for BufferData<'_, T> {}

impl<'a, T> From<&'a [T]> for BufferData<'a, T> {
    fn from(slice: &'a [T]) -> Self {
        Self {
            data: slice.as_ptr(),
            length: slice.len(),
            shared: false,
            lifetime: PhantomData,
        }
    }
}

impl<'a, T: Copy> BufferData<'a, T> {
    pub fn len(&self) -> usize {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// `None` si el trozo se sale.
    pub fn get(self, range: Range<usize>) -> Option<Self> {
        (range.start <= range.end && range.end <= self.length).then(|| Self {
            // SAFETY: el principio está dentro de los datos, o justo al final.
            data: unsafe { self.data.add(range.start) },
            length: range.end - range.start,
            ..self
        })
    }

    pub fn get_from(self, start: usize) -> Option<Self> {
        self.get(start..self.length.max(start))
    }

    pub fn read(self) -> Cow<'a, [T]> {
        if !self.shared {
            // SAFETY: los datos no son de otro hilo, y `NoGC` impide soltarlos mientras dure `'a`.
            return Cow::Borrowed(unsafe { std::slice::from_raw_parts(self.data, self.length) });
        }
        let mut copy = Vec::with_capacity(self.length);
        // SAFETY: hay sitio para `length` elementos, que son números: cualquier valor es válido.
        unsafe {
            self.copy_to_pointer(copy.as_mut_ptr());
            copy.set_len(self.length);
        }
        Cow::Owned(copy)
    }

    /// `destination` tiene que medir lo mismo.
    pub fn copy_to(self, destination: &mut [T]) {
        assert_eq!(self.length, destination.len());
        // SAFETY: se acaba de comprobar el tamaño.
        unsafe { self.copy_to_pointer(destination.as_mut_ptr()) }
    }

    unsafe fn copy_to_pointer(self, destination: *mut T) {
        unsafe {
            if self.shared {
                let bytes = self.length * size_of::<T>();
                copy_racy::<true>(self.data.cast_mut().cast(), destination.cast(), bytes);
            } else {
                ptr::copy_nonoverlapping(self.data, destination, self.length);
            }
        }
    }
}

/// Copia `length` bytes entre memoria compartida y memoria propia: hacia la propia si `READ`. Lo que
/// otro hilo cambie a la vez puede llegar a medias, como en JavaScript, pero sin más efectos.
unsafe fn copy_racy<const READ: bool>(shared: *mut u8, own: *mut u8, length: usize) {
    const WORD: usize = size_of::<u64>();
    let head = shared.align_offset(WORD).min(length);
    let tail = head + (length - head) / WORD * WORD;
    // SAFETY: quien llama garantiza `length` bytes en los dos lados, y la parte central está
    // alineada para `AtomicU64`.
    unsafe {
        for at in (0..head).chain(tail..length) {
            let shared = AtomicU8::from_ptr(shared.add(at));
            if READ {
                own.add(at).write(shared.load(Ordering::Relaxed));
            } else {
                shared.store(own.add(at).read(), Ordering::Relaxed);
            }
        }
        for at in (head..tail).step_by(WORD) {
            let shared = AtomicU64::from_ptr(shared.add(at).cast());
            let own = own.add(at).cast::<u64>();
            if READ {
                own.write_unaligned(shared.load(Ordering::Relaxed));
            } else {
                shared.store(own.read_unaligned(), Ordering::Relaxed);
            }
        }
    }
}

/// Cambio local de Oxido: un búfer de un parámetro `[AllowShared]`. A diferencia de [`TypedArray`],
/// admite memoria compartida, y por eso no da acceso directo a los datos.
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
pub struct MaybeShared<T, S> {
    object: S,
    kind: PhantomData<T>,
}

impl<T: TypedArrayElement + 'static, S: JSObjectStorage> MaybeShared<T, S> {
    /// Falla si el objeto no es del tipo pedido.
    pub fn from(object: *mut JSObject) -> Result<Self, ()> {
        if object.is_null() {
            return Err(());
        }
        // SAFETY: `object` es un objeto vivo.
        let unwrapped = unsafe {
            if Self::is_whole_buffer() {
                UnwrapArrayBufferMaybeShared(object)
            } else {
                T::unwrap_array(object)
            }
        };
        if unwrapped.is_null() {
            return Err(());
        }
        Ok(Self {
            object: S::from_raw(unwrapped),
            kind: PhantomData,
        })
    }

    fn is_whole_buffer() -> bool {
        std::any::TypeId::of::<T>() == std::any::TypeId::of::<ArrayBufferU8>()
    }

    fn raw_data(&self) -> (*mut T::Element, usize, bool) {
        let mut bytes = 0;
        let mut shared = false;
        let mut data = ptr::null_mut();
        let get = if Self::is_whole_buffer() {
            GetArrayBufferMaybeSharedLengthAndData
        } else {
            GetArrayBufferViewLengthAndData
        };
        // SAFETY: `from` ha comprobado que el objeto es del tipo que espera `get`.
        unsafe { get(self.object.as_raw(), &mut bytes, &mut shared, &mut data) };
        if data.is_null() {
            return (ptr::NonNull::dangling().as_ptr(), 0, false);
        }
        (data.cast(), bytes / size_of::<T::Element>(), shared)
    }

    /// Los datos; ninguno si el búfer se ha transferido.
    pub fn data<'a>(&self, _no_gc: &'a NoGC) -> BufferData<'a, T::Element> {
        let (data, length, shared) = self.raw_data();
        BufferData {
            data,
            length,
            shared,
            lifetime: PhantomData,
        }
    }

    /// Como mucho los `count` primeros elementos.
    pub fn first(&self, count: usize) -> Vec<T::Element> {
        let (data, length, shared) = self.raw_data();
        let data = BufferData {
            data: data.cast_const(),
            length: length.min(count),
            shared,
            lifetime: PhantomData,
        };
        // Se copia antes de devolver el control a nadie que pueda soltar el búfer.
        data.read().into_owned()
    }

    /// El número de elementos.
    pub fn len(&self) -> usize {
        self.raw_data().1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Escribe `source` a partir del elemento `start`. Falla si no cabe.
    pub fn write(&self, _no_gc: &NoGC, start: usize, source: &[T::Element]) -> Result<(), ()> {
        let (data, length, shared) = self.raw_data();
        if start > length || source.len() > length - start {
            return Err(());
        }
        // SAFETY: cabe, y `source` es memoria de Rust, que no puede ser la de un búfer.
        unsafe {
            let destination = data.add(start);
            if shared {
                let source_bytes = source.as_ptr().cast_mut().cast();
                copy_racy::<false>(destination.cast(), source_bytes, size_of_val(source));
            } else {
                ptr::copy_nonoverlapping(source.as_ptr(), destination, source.len());
            }
        }
        Ok(())
    }
}

impl<S: JSObjectStorage> MaybeShared<ArrayBufferViewU8, S> {
    pub fn get_array_type(&self) -> Type {
        // SAFETY: es una vista.
        unsafe { JS_GetArrayBufferViewType(self.object.as_raw()) }
    }

    /// Lo que mide cada elemento de la vista; un `DataView` va por bytes.
    pub fn element_size(&self) -> usize {
        self.get_array_type().byte_size().unwrap_or(1)
    }
}

impl<T, S: JSObjectStorage> ToJSValConvertible for MaybeShared<T, S> {
    fn to_jsval(&self, cx: &mut JSContext, rval: SafeMutableHandleValue) {
        self.object.as_raw().to_jsval(cx, rval);
    }
}

unsafe impl<T> CustomTrace for MaybeShared<T, *mut JSObject> {
    fn trace(&self, trc: *mut JSTracer) {
        CustomTrace::trace(&self.object, trc);
    }
}

unsafe impl<T> js::gc::Traceable for MaybeShared<T, Box<Heap<*mut JSObject>>> {
    unsafe fn trace(&self, trc: *mut JSTracer) {
        unsafe { js::gc::Traceable::trace(&self.object, trc) };
    }
}

macro_rules! maybe_shared_alias {
    ($name:ident, $heap_name:ident, $element:ty) => {
        pub type $name = MaybeShared<$element, *mut JSObject>;
        pub type $heap_name = MaybeShared<$element, Box<Heap<*mut JSObject>>>;
    };
}

maybe_shared_alias!(MaybeSharedUint8Array, MaybeSharedHeapUint8Array, Uint8);
maybe_shared_alias!(MaybeSharedInt32Array, MaybeSharedHeapInt32Array, Int32);
maybe_shared_alias!(MaybeSharedUint32Array, MaybeSharedHeapUint32Array, Uint32);
maybe_shared_alias!(MaybeSharedFloat32Array, MaybeSharedHeapFloat32Array, Float32);
maybe_shared_alias!(MaybeSharedArrayBuffer, MaybeSharedHeapArrayBuffer, ArrayBufferU8);
maybe_shared_alias!(
    MaybeSharedArrayBufferView,
    MaybeSharedHeapArrayBufferView,
    ArrayBufferViewU8
);

/// Cambio local de Oxido: [`get_buffer_source_slice`] para un `AllowSharedBufferSource`.
pub fn get_maybe_shared_buffer_source<'a>(
    source: &MaybeSharedArrayBufferViewOrMaybeSharedArrayBuffer,
    no_gc: &'a NoGC,
) -> BufferData<'a, u8> {
    match source {
        MaybeSharedArrayBufferViewOrMaybeSharedArrayBuffer::ArrayBufferView(view) => {
            view.data(no_gc)
        },
        MaybeSharedArrayBufferViewOrMaybeSharedArrayBuffer::ArrayBuffer(buffer) => {
            buffer.data(no_gc)
        },
    }
}
